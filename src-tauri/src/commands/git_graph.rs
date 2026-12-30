//! Bounded, cancellable Git history reads. No repository index or background history cache.
use super::git;
use super::git::git_cmd;
use super::git_command_history::StreamCommand;
use crate::{
    error::{AppError, AppResult},
    paths,
    state::AppState,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{BufRead, BufReader, Cursor, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{Manager, State, Window};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProfileLimits {
    pub page: usize,
    pub refs: usize,
    pub output_bytes: usize,
    pub rebase_commits: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GraphLimits {
    pub max_parents_per_commit: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GitLimits {
    pub normal: ProfileLimits,
    pub light: ProfileLimits,
    pub read_jobs: usize,
    pub read_timeout_seconds: u64,
    pub operation_timeout_seconds: u64,
    pub stderr_bytes: usize,
    pub structured_bytes: usize,
    pub mutation_log_bytes: usize,
    pub hash_buffer_bytes: usize,
    pub rebase_message_bytes: usize,
    pub rebase_plan_bytes: usize,
    pub graph: GraphLimits,
    pub command_history: CommandHistoryLimits,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CommandHistoryLimits {
    pub max_entries: usize,
    pub command_bytes: usize,
    pub output_bytes: usize,
    pub storage_bytes: u64,
    pub memory_projects: usize,
    pub pending_writes: usize,
}
pub(super) fn limits() -> &'static GitLimits {
    static LIMITS: std::sync::OnceLock<GitLimits> = std::sync::OnceLock::new();
    LIMITS.get_or_init(|| {
        serde_json::from_str(include_str!(
            "../../../src/features/git/lib/gitUiLimits.json"
        ))
        .expect("static Git limits")
    })
}
pub(super) fn profile(light: bool) -> &'static ProfileLimits {
    if light {
        &limits().light
    } else {
        &limits().normal
    }
}
pub struct GitReadJob {
    pub owner: String,
    pub root: String,
    pub cancel: AtomicBool,
}
type ReadKey = (String, String);
const EARLY_CANCEL_LIMIT: usize = 128;

#[derive(Default)]
pub struct GitReads {
    pub active: HashMap<ReadKey, Arc<GitReadJob>>,
    // A synchronous cancel IPC may run before an async command reaches registration.
    // Store only request identities, under the same lock as the active jobs.
    cancelled: VecDeque<(Instant, ReadKey)>,
}

impl GitReads {
    fn prune(&mut self) {
        let ttl = Duration::from_secs(limits().read_timeout_seconds);
        while self
            .cancelled
            .front()
            .is_some_and(|(at, _)| at.elapsed() >= ttl)
        {
            self.cancelled.pop_front();
        }
    }

    fn cancel(&mut self, owner: &str, id: String) {
        if id.is_empty() || id.len() > 160 {
            return;
        }
        let key = (owner.to_owned(), id);
        if let Some(job) = self.active.get(&key) {
            job.cancel.store(true, Ordering::Relaxed);
            return;
        }
        // The UI uses a UUID (optionally prefixed) for each request. Do not carry
        // a late stop over to the next use of a reusable legacy identifier.
        if key
            .1
            .rsplit(':')
            .next()
            .is_none_or(|s| uuid::Uuid::try_parse(s).is_err())
        {
            return;
        }
        self.prune();
        self.cancelled.retain(|(_, old)| old != &key);
        if self.cancelled.len() >= EARLY_CANCEL_LIMIT {
            self.cancelled.pop_front();
        }
        self.cancelled.push_back((Instant::now(), key));
    }
}

pub fn cancel_matching(state: &AppState, owner: &str, root: Option<&str>) {
    for job in state.git_reads.lock().active.values() {
        if job.owner == owner
            && root.is_none_or(|root| paths::same_path(Path::new(&job.root), Path::new(root)))
        {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
}
pub(super) struct ReadGuard<'a> {
    state: &'a AppState,
    key: ReadKey,
    pub(super) job: Arc<GitReadJob>,
}
impl Drop for ReadGuard<'_> {
    fn drop(&mut self) {
        let mut reads = self.state.git_reads.lock();
        let jobs = &mut reads.active;
        if jobs
            .get(&self.key)
            .is_some_and(|job| Arc::ptr_eq(job, &self.job))
        {
            jobs.remove(&self.key);
        }
    }
}
pub(super) fn register_read_job<'a>(
    state: &'a AppState,
    window: &Window,
    root: &str,
    id: &str,
) -> AppResult<ReadGuard<'a>> {
    register_for_owner(state, window.label(), root, id)
}

fn register_for_owner<'a>(
    state: &'a AppState,
    owner: &str,
    root: &str,
    id: &str,
) -> AppResult<ReadGuard<'a>> {
    if id.is_empty() || id.len() > 160 {
        return Err(AppError::c("git.invalidQuery"));
    }
    let key = (owner.to_owned(), id.to_owned());
    let mut reads = state.git_reads.lock();
    reads.prune();
    if let Some(index) = reads.cancelled.iter().position(|(_, old)| old == &key) {
        reads.cancelled.remove(index);
        return Err(AppError::c("git.readCancelled"));
    }
    let jobs = &mut reads.active;
    if let Some(old) = jobs.remove(&key) {
        old.cancel.store(true, Ordering::Relaxed);
    }
    if jobs.values().filter(|job| job.owner == owner).count() >= limits().read_jobs {
        return Err(AppError::c("git.readBusy"));
    }
    let job = Arc::new(GitReadJob {
        owner: owner.to_owned(),
        root: root.into(),
        cancel: AtomicBool::new(false),
    });
    jobs.insert(key.clone(), job.clone());
    Ok(ReadGuard { state, key, job })
}
pub(super) fn read_job<'a>(
    state: &'a AppState,
    window: &Window,
    root: &str,
    id: &str,
) -> AppResult<ReadGuard<'a>> {
    let guard = register_read_job(state, window, root, id)?;
    if !root.is_empty() {
        super::git::require_work_repo(root)?;
    }
    Ok(guard)
}

#[tauri::command]
pub fn git_cancel_read(state: State<'_, AppState>, window: Window, request_id: String) {
    state.git_reads.lock().cancel(window.label(), request_id);
}
pub(super) fn valid_sha(sha: &str) -> AppResult<()> {
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::c("git.invalidSha"));
    }
    Ok(())
}
/// Drain a pipe without ever retaining more than the cap.
fn capped<R: Read>(mut pipe: R, cap: usize) -> std::io::Result<Vec<u8>> {
    let mut data = Vec::new();
    (&mut pipe).take(cap as u64).read_to_end(&mut data)?;
    std::io::copy(&mut pipe, &mut std::io::sink())?;
    Ok(data)
}

const TRACE2_LINE_BYTES: usize = 64 * 1024;
const TRACE2_PENDING_HOOKS: usize = 64;

#[derive(Deserialize)]
struct Trace2Event {
    event: String,
    sid: String,
    #[serde(default)]
    child_id: Option<u64>,
    #[serde(default)]
    child_class: Option<String>,
    #[serde(default)]
    hook_name: Option<String>,
    #[serde(default)]
    argv: Vec<String>,
    #[serde(default)]
    code: Option<i64>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    time: Option<String>,
}

#[derive(Default)]
pub(super) struct TraceStderr {
    pub(super) output: Vec<u8>,
    pub(super) failed_hook: bool,
}

fn blocking_hook(name: &str, argv: &[String]) -> bool {
    match name {
        "pre-commit" | "prepare-commit-msg" | "commit-msg" | "pre-merge-commit"
        | "applypatch-msg" | "pre-applypatch" | "pre-rebase" | "pre-push" => true,
        // Only the prepared phase can veto a ref transaction. Failures from the committed or
        // aborted notification phases are ignored by Git and must not enable the bypass action.
        "reference-transaction" => argv.get(1).is_some_and(|phase| phase == "prepared"),
        _ => false,
    }
}

fn trace_event(line: &[u8]) -> Option<Trace2Event> {
    let event = serde_json::from_slice::<Trace2Event>(line).ok()?;
    (!event.sid.is_empty() && event.file.is_some() && event.time.is_some()).then_some(event)
}

/// Remove Git Trace2 diagnostics from the captured trace stream while retaining a bounded copy of
/// hook output and the fact that a blocking hook rejected the command. The runtime destination is
/// the trace file owned by [`HookTrace`]; the same parser also accepts a stream for tests.
pub(super) fn capture_trace_with_hooks<R: Read>(
    mut trace: R,
    cap: usize,
) -> std::io::Result<TraceStderr> {
    let mut output = Vec::with_capacity(cap.min(16 * 1024));
    let mut line = Vec::with_capacity(1024);
    let mut oversized_line = false;
    let mut buffer = [0; 8192];
    let mut hooks = HashMap::<(String, u64), ()>::new();
    let mut failed_hook = false;

    let consume_line = |line: &[u8],
                        oversized: bool,
                        output: &mut Vec<u8>,
                        hooks: &mut HashMap<(String, u64), ()>,
                        failed_hook: &mut bool| {
        let trace = if oversized && line.starts_with(b"{\"event\":") {
            // Large Trace2 argv records are irrelevant here; discard them without allocating the
            // rest of the line, while keeping parsing limited to small hook lifecycle events.
            true
        } else {
            trace_event(line).is_some_and(|event| {
                match event.event.as_str() {
                    "child_start"
                        if event.child_class.as_deref() == Some("hook")
                            && event
                                .hook_name
                                .as_deref()
                                .is_some_and(|name| blocking_hook(name, &event.argv)) =>
                    {
                        if let Some(child_id) = event.child_id {
                            let key = (event.sid, child_id);
                            if hooks.contains_key(&key) || hooks.len() < TRACE2_PENDING_HOOKS {
                                hooks.insert(key, ());
                            }
                        }
                    }
                    "child_exit" => {
                        if let Some(child_id) = event.child_id {
                            if hooks.remove(&(event.sid, child_id)).is_some()
                                && event.code.is_some_and(|code| code != 0)
                            {
                                *failed_hook = true;
                            }
                        }
                    }
                    _ => {}
                }
                true
            })
        };
        if !trace {
            let remaining = cap.saturating_sub(output.len());
            if remaining > 0 {
                let count = line.len().min(remaining);
                output.extend_from_slice(&line[..count]);
                if count == line.len() && output.len() < cap {
                    output.push(b'\n');
                }
            }
        }
    };

    loop {
        let count = trace.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        for byte in &buffer[..count] {
            if *byte == b'\n' {
                consume_line(
                    &line,
                    oversized_line,
                    &mut output,
                    &mut hooks,
                    &mut failed_hook,
                );
                line.clear();
                oversized_line = false;
            } else if line.len() < TRACE2_LINE_BYTES {
                line.push(*byte);
            } else {
                oversized_line = true;
            }
        }
    }
    if !line.is_empty() {
        consume_line(
            &line,
            oversized_line,
            &mut output,
            &mut hooks,
            &mut failed_hook,
        );
    }
    Ok(TraceStderr {
        output,
        failed_hook,
    })
}

/// Trace2 destination owned by GitGT for one Git invocation.
///
/// Trace2 targets passed with `-c` or `GIT_CONFIG_COUNT` are not read during Git startup, so this
/// uses a temporary global config that includes the caller's real global config. The trace goes to
/// a private file rather than stderr: `GIT_TRACE2_EVENT` is never added to the environment that
/// credential helpers and other network children inherit, and trace diagnostics never enter the
/// user-visible command transcript.
pub(super) struct HookTrace {
    directory: PathBuf,
    config: PathBuf,
    trace: PathBuf,
}

impl HookTrace {
    pub(super) fn new() -> std::io::Result<Self> {
        let directory = std::env::temp_dir().join(format!(
            "gitgt-hook-trace-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir(&directory)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
        }
        let config = directory.join("global.gitconfig");
        let trace = directory.join("trace.jsonl");
        let mut contents = String::new();
        for path in caller_global_configs() {
            contents.push_str(&format!(
                "[include]\n\tpath = \"{}\"\n",
                config_path_value(&path)
            ));
        }
        contents.push_str(&format!(
            "[trace2]\n\teventTarget = \"{}\"\n",
            config_path_value(&trace)
        ));
        std::fs::write(&config, contents)?;
        Ok(Self {
            directory,
            config,
            trace,
        })
    }

    pub(super) fn configure(&self, command: &mut Command) {
        command.env("GIT_CONFIG_GLOBAL", &self.config);
    }

    pub(super) fn failed_hook(&self) -> bool {
        std::fs::File::open(&self.trace)
            .ok()
            .and_then(|file| capture_trace_with_hooks(BufReader::new(file), 0).ok())
            .is_some_and(|trace| trace.failed_hook)
    }
}

impl Drop for HookTrace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn config_path_value(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .replace('"', "\\\"")
}

/// Global config files Git would read for this command. Setting `GIT_CONFIG_GLOBAL` replaces the
/// default lookup, so the temporary config has to include the same files to stay transparent.
fn caller_global_configs() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(configured) = std::env::var_os("GIT_CONFIG_GLOBAL") {
        if configured.is_empty() {
            return paths;
        }
        let path = PathBuf::from(configured);
        let path = if path.is_absolute() {
            path
        } else {
            std::env::current_dir()
                .map(|directory| directory.join(&path))
                .unwrap_or(path)
        };
        if path.is_file() {
            paths.push(path);
        }
        return paths;
    }
    let xdg_home = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let home = std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .or_else(|| {
            let drive = std::env::var_os("HOMEDRIVE")?;
            let path = std::env::var_os("HOMEPATH")?;
            if drive.is_empty() || path.is_empty() {
                return None;
            }
            let mut joined = drive;
            joined.push(path);
            Some(PathBuf::from(joined))
        });
    if let Some(config_home) = xdg_home.or_else(|| home.as_ref().map(|home| home.join(".config"))) {
        let xdg_config = config_home.join("git").join("config");
        if xdg_config.is_file() {
            paths.push(xdg_config);
        }
    }
    if let Some(home) = home {
        let dot_config = home.join(".gitconfig");
        if dot_config.is_file() {
            paths.push(dot_config);
        }
    }
    paths
}

pub(super) struct CaptureReader<'a, R = std::process::ChildStdout> {
    inner: R,
    captured: Option<&'a mut Vec<u8>>,
}
impl<R: Read> Read for CaptureReader<'_, R> {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        let count = self.inner.read(output)?;
        if let Some(captured) = &mut self.captured {
            let remaining =
                super::git_command_history::capture_limit().saturating_sub(captured.len());
            captured.extend_from_slice(&output[..count.min(remaining)]);
        }
        Ok(count)
    }
}

fn read_stdout<R: Read, T>(
    inner: R,
    record: bool,
    reader: impl FnOnce(CaptureReader<'_, R>) -> std::io::Result<T>,
) -> (std::io::Result<T>, Vec<u8>) {
    let mut captured = Vec::new();
    let output = reader(CaptureReader {
        inner,
        captured: record.then_some(&mut captured),
    });
    (output, captured)
}
/// Local previews must never initiate a partial-clone fetch, even with an older Git.
pub(super) fn local_git(root: &str) -> Command {
    let mut command = git_cmd(root);
    command
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "");
    command
}
pub(super) fn local_bounded(
    root: &str,
    args: &[&str],
    cap: usize,
    cancel: &AtomicBool,
) -> AppResult<Vec<u8>> {
    run_command(
        local_git(root).args(args),
        root,
        &strings(args),
        cap,
        Some(cancel),
        None,
    )
}
pub(super) fn bounded(
    root: &str,
    args: &[String],
    cap: usize,
    cancel: Option<&AtomicBool>,
) -> AppResult<Vec<u8>> {
    let mut command = git_cmd(root);
    command.args(args);
    run_command(&mut command, root, args, cap, cancel, None)
}
/// Each command owns a process group, including its credential/SSH/editor helpers.
fn isolate(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = command;
}
fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    unsafe {
        libc::kill(-(child.id() as i32), libc::SIGKILL);
    }
    #[cfg(windows)]
    {
        if !crate::proc::may_still_be_running(child) {
            return;
        }
        let _ = crate::proc::command("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}
/// Reader closures retain only their page; cancellation always kills and joins every pipe reader.
pub(super) fn stream<'a, T: Send + 'static>(
    command: impl Into<StreamCommand<'a>>,
    root: &str,
    args: &[String],
    cancel: Option<&AtomicBool>,
    input: Option<&[u8]>,
    seconds: u64,
    enough: Arc<AtomicBool>,
    reader: impl FnOnce(CaptureReader<'_>) -> std::io::Result<T> + Send + 'static,
) -> AppResult<T> {
    stream_inner(
        command, root, args, cancel, input, seconds, enough, false, reader,
    )
}

fn stream_inner<'a, T: Send + 'static>(
    command: impl Into<StreamCommand<'a>>,
    root: &str,
    args: &[String],
    cancel: Option<&AtomicBool>,
    input: Option<&[u8]>,
    seconds: u64,
    enough: Arc<AtomicBool>,
    capture_hook_trace: bool,
    reader: impl FnOnce(CaptureReader<'_>) -> std::io::Result<T> + Send + 'static,
) -> AppResult<T> {
    let (command, mut command_log) = command.into().start(root);
    let hook_trace = if capture_hook_trace && std::env::var_os("GIT_TRACE2_EVENT").is_none() {
        HookTrace::new().ok()
    } else {
        None
    };
    if let Some(trace) = &hook_trace {
        trace.configure(command);
    }
    if let Err(error) = super::git_transport::prepare(command, root, args, cancel) {
        if let Some(log) = command_log.take() {
            log.fail(error.to_string());
        }
        return Err(error);
    }
    isolate(command);
    command.stdin(if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::c("git.spawnFailed"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::c("git.spawnFailed"))?;
    let record_stdout = command_log.is_some();
    let out = std::thread::spawn(move || read_stdout(stdout, record_stdout, reader));
    let err = std::thread::spawn(move || {
        capped(stderr, limits().stderr_bytes).map(|output| TraceStderr {
            output,
            failed_hook: false,
        })
    });
    let writer = input.map(|input| {
        let input = input.to_vec();
        let pipe = child.stdin.take();
        std::thread::spawn(move || {
            if let Some(mut pipe) = pipe {
                let _ = pipe.write_all(&input);
            }
        })
    });
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut stopped = None;
    let status = loop {
        if enough.load(Ordering::Relaxed)
            || cancel.is_some_and(|flag| flag.load(Ordering::Relaxed))
            || Instant::now() > deadline
        {
            if !enough.load(Ordering::Relaxed) {
                stopped = Some(if Instant::now() > deadline {
                    "git.readTimeout"
                } else {
                    "git.readCancelled"
                });
            }
            // A bounded Git log often exits before the reader marks its page complete.
            // Avoid launching Windows taskkill for that already-finished process.
            if let Ok(Some(status)) = child.try_wait() {
                break Ok(status);
            }
            kill_group(&mut child);
            break child.wait();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(error) => {
                kill_group(&mut child);
                let _ = child.wait();
                break Err(error);
            }
        }
    };
    // Unix helpers can retain inherited pipes. On Windows the parent has already
    // exited here; taskkill cannot recover its tree and adds a process per read.
    #[cfg(unix)]
    kill_group(&mut child);
    let output = out.join();
    let error = err.join();
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let (output, stdout_capture) = output.map_err(|_| AppError::c("git.readFailed"))?;
    let output = output?;
    let error = error.map_err(|_| AppError::c("git.readFailed"))??;
    if let Some(code) = stopped {
        if let Some(log) = command_log.take() {
            log.finish(false, None, &stdout_capture, &error.output, Some(code));
        }
        return Err(AppError::c(code));
    }
    let status = match status {
        Ok(status) => status,
        Err(error) => {
            if let Some(log) = command_log.take() {
                let detail = error.to_string();
                log.finish(
                    false,
                    None,
                    &stdout_capture,
                    detail.as_bytes(),
                    Some(&detail),
                );
            }
            return Err(AppError::from(error));
        }
    };
    if let Some(log) = command_log.take() {
        let detail =
            (!status.success()).then(|| format!("Git exited with code {:?}", status.code()));
        log.finish(
            status.success(),
            status.code(),
            &stdout_capture,
            &error.output,
            detail.as_deref(),
        );
    }
    let failed_hook = hook_trace.as_ref().is_some_and(HookTrace::failed_hook) || error.failed_hook;
    if !status.success() && !enough.load(Ordering::Relaxed) {
        let mut git_error = AppError::git(
            root,
            args,
            status.code(),
            String::from_utf8_lossy(&error.output).trim(),
        );
        if failed_hook {
            git_error.params.insert("failedHook", "true".to_owned());
        }
        return Err(git_error);
    }
    Ok(output)
}
/// Mutation logs are presentation data, not structured results: drain them without failing a successful write.
pub(super) fn run_mutation_timeout<'a>(
    command: impl Into<StreamCommand<'a>>,
    root: &str,
    args: &[String],
    cancel: Option<&AtomicBool>,
    seconds: u64,
) -> AppResult<Vec<u8>> {
    stream(
        command,
        root,
        args,
        cancel,
        None,
        seconds,
        Arc::new(AtomicBool::new(false)),
        |stdout| capped(stdout, limits().mutation_log_bytes),
    )
}
/// Capture the Git-reported hook identity for operations that may stop in a continuable state.
/// A caller-owned Trace2 target is left untouched and therefore disables this extra capture.
pub(super) fn run_mutation_timeout_with_hook_detection<'a>(
    command: impl Into<StreamCommand<'a>>,
    root: &str,
    args: &[String],
    seconds: u64,
) -> AppResult<Vec<u8>> {
    if std::env::var_os("GIT_TRACE2_EVENT").is_some() {
        return run_mutation_timeout(command, root, args, None, seconds);
    }
    stream_inner(
        command,
        root,
        args,
        None,
        None,
        seconds,
        Arc::new(AtomicBool::new(false)),
        true,
        |stdout| capped(stdout, limits().mutation_log_bytes),
    )
}
/// A confirmation fingerprint consumes the complete output with a fixed buffer, never a diff-sized allocation.
pub(super) fn hash_output(root: &str, args: &[String]) -> AppResult<[u8; 32]> {
    let mut command = git_cmd(root);
    command.args(args);
    stream(
        &mut command,
        root,
        args,
        None,
        None,
        limits().operation_timeout_seconds,
        Arc::new(AtomicBool::new(false)),
        |mut stdout| {
            let mut digest = Sha256::new();
            let mut buffer = vec![0; limits().hash_buffer_bytes];
            loop {
                let count = stdout.read(&mut buffer)?;
                if count == 0 {
                    break;
                }
                digest.update(&buffer[..count]);
            }
            Ok(digest.finalize().into())
        },
    )
}
pub(super) fn run_command_timeout<'a>(
    command: impl Into<StreamCommand<'a>>,
    root: &str,
    args: &[String],
    cap: usize,
    cancel: Option<&AtomicBool>,
    input: Option<&[u8]>,
    seconds: u64,
) -> AppResult<Vec<u8>> {
    let output = stream(
        command,
        root,
        args,
        cancel,
        input,
        seconds,
        Arc::new(AtomicBool::new(false)),
        move |stdout| capped(stdout, cap + 1),
    )?;
    if output.len() > cap {
        return Err(AppError::c("git.outputLimit"));
    }
    Ok(output)
}
pub(super) fn run_command(
    command: &mut Command,
    root: &str,
    args: &[String],
    cap: usize,
    cancel: Option<&AtomicBool>,
    input: Option<&[u8]>,
) -> AppResult<Vec<u8>> {
    run_command_timeout(
        command,
        root,
        args,
        cap,
        cancel,
        input,
        limits().read_timeout_seconds,
    )
}
pub(super) fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|value| (*value).into()).collect()
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRef {
    pub name: String,
    pub kind: String,
    pub sha: String,
    pub ahead: u32,
    pub behind: u32,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCommit {
    pub sha: String,
    pub parents: Vec<String>,
    pub parents_truncated: bool,
    pub subject: String,
    pub author: String,
    pub email: String,
    pub time: i64,
}

const GRAPH_PARENT_FIELD_BYTES: usize = 64 * 1024;

fn graph_parents(field: &str, limit: usize, field_was_capped: bool) -> (Vec<String>, bool) {
    let mut fields = field.split_whitespace();
    let parents = fields
        .by_ref()
        .take(limit)
        .map(String::from)
        .collect::<Vec<_>>();
    let truncated = field_was_capped || fields.next().is_some();
    (parents, truncated)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLayoutSeedCommit {
    pub sha: String,
    pub parents: Vec<String>,
    pub parents_truncated: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphPage {
    pub commits: Vec<GraphCommit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_seed: Option<Vec<GraphLayoutSeedCommit>>,
    pub refs: Vec<GraphRef>,
    pub head: String,
    pub branch: String,
    pub baseline: Option<String>,
    pub snapshot: String,
    pub offset: usize,
    pub has_more: bool,
    pub total: Option<usize>,
    pub branches: Vec<String>,
    pub sources: Vec<String>,
}

struct RefSnapshot {
    refs: Vec<GraphRef>,
    branches: Vec<String>,
    head: String,
    branch: String,
    snapshot: String,
    sources: Vec<String>,
    related: Vec<String>,
}
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphQuery {
    pub scope: String,
    pub remote: bool,
    #[serde(default)]
    pub related_remotes: bool,
    #[serde(default)]
    pub remote_tags: Option<bool>,
    pub ascending: bool,
    pub search: String,
    pub offset: usize,
    pub limit: usize,
    pub snapshot: Option<String>,
    pub light: bool,
    #[serde(default)]
    pub include_layout_seed: bool,
    pub branch: Option<String>,
    pub total: Option<usize>,
    #[serde(default)]
    pub remote_source: Option<String>,
    // Only the explicit, bounded code search endpoint can opt into reading blobs.
    #[serde(skip)]
    pub(super) pickaxe: Option<String>,
}
impl GraphQuery {
    fn command(&self, root: &str) -> Command {
        if self.pickaxe.is_some() {
            local_git(root)
        } else {
            git_cmd(root)
        }
    }
}
const MAX_GRAPH_LAYOUT_SEED_COMMITS: usize = 10_000;
const SEED_ENTRY_OVERHEAD: usize = 32;

// Even a root with no parents needs a full object ID (40 or 64 hex digits).
fn seed_may_fit(count: usize, budget: usize) -> bool {
    count <= MAX_GRAPH_LAYOUT_SEED_COMMITS && count <= budget / (40 + SEED_ENTRY_OVERHEAD)
}
fn remote_names(root: &str, cancel: &AtomicBool) -> AppResult<Vec<String>> {
    let names = bounded(
        root,
        &strings(&["remote"]),
        limits().structured_bytes,
        Some(cancel),
    )?;
    Ok(String::from_utf8_lossy(&names)
        .lines()
        .map(str::to_owned)
        .collect())
}
fn read_refs(
    root: &str,
    query: &GraphQuery,
    cancel: &AtomicBool,
    commit_shas: Option<HashSet<String>>,
) -> AppResult<RefSnapshot> {
    let args = strings(&[
        "for-each-ref",
        "--sort=refname",
        "--format=%(objectname)%00%(refname)%00%(*objectname)%00%(upstream:track)%00%(upstream)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
        "refs/gitgt/remote-tags",
    ]);
    let mut command = query.command(root);
    command.args(&args);
    let max = profile(query.light).refs;
    let byte_cap = profile(query.light).output_bytes;
    let show_remote = query.remote;
    let show_remote_tags = query.remote_tags.unwrap_or(query.remote);
    let related_only = query.related_remotes;
    let source = query
        .remote_source
        .clone()
        .filter(|source| !source.is_empty());
    let related_source = source.clone();
    // Graph filtering needs names only, never remote URLs or credential probes.
    let known_sources = remote_names(root, cancel)?;
    let sources = known_sources.clone();
    let collect_branches = query.snapshot.is_none() && commit_shas.is_none();
    let search = query.search.to_lowercase();
    let (mut refs, branches, digest, related) = stream(
        &mut command,
        root,
        &args,
        Some(cancel),
        None,
        limits().read_timeout_seconds,
        Arc::new(AtomicBool::new(false)),
        move |stdout| {
            let mut reader = BufReader::new(stdout);
            let mut refs = Vec::new();
            let mut branches = Vec::new();
            let mut refs_bytes = 0usize;
            let mut branches_bytes = 0usize;
            let mut digest = Sha256::new();
            let mut related_candidates = HashSet::new();
            let mut related = HashSet::new();
            let mut related_bytes = 0usize;
            while let Some(line) = record(&mut reader, b'\n', 16 * 1024)? {
                digest.update(&line);
                digest.update(b"\n");
                let text = String::from_utf8_lossy(&line);
                let parts: Vec<_> = text.split('\0').collect();
                if parts.len() < 2 {
                    continue;
                }
                let (kind, name) = if let Some(name) = parts[1].strip_prefix("refs/heads/") {
                    ("local", name)
                } else if let Some(name) = parts[1].strip_prefix("refs/remotes/") {
                    ("remote", name)
                } else if let Some(name) = parts[1].strip_prefix("refs/gitgt/remote-tags/") {
                    ("remote-tag", name)
                } else if let Some(name) = parts[1].strip_prefix("refs/tags/") {
                    ("tag", name)
                } else {
                    continue;
                };
                if related_only && kind == "local" {
                    if let Some(upstream) = parts
                        .get(4)
                        .filter(|value| value.starts_with("refs/remotes/"))
                    {
                        if related_candidates.insert((*upstream).to_owned()) {
                            related_bytes += upstream.len();
                            if related_candidates.len() > max || related_bytes > byte_cap {
                                return Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Related branch references exceed the graph budget",
                                ));
                            }
                        }
                    }
                }
                if related_only && kind == "remote" && related_candidates.contains(parts[1]) {
                    related.insert(parts[1].to_owned());
                }
                if collect_branches
                    && kind == "local"
                    && branches.len() < max
                    && branches_bytes + name.len() <= byte_cap
                {
                    branches_bytes += name.len();
                    branches.push(name.to_owned());
                }
                if kind == "remote-tag"
                    && !known_sources
                        .iter()
                        .any(|source| name.starts_with(&format!("{source}/")))
                {
                    continue;
                }
                // Excess decorations are omitted; they never prevent selecting a branch or reading history.
                if (kind == "remote" || kind == "remote-tag")
                    && ((kind == "remote" && !show_remote)
                        || (kind == "remote-tag" && !show_remote_tags)
                        || source
                            .as_ref()
                            .is_some_and(|source| !name.starts_with(&format!("{source}/"))))
                {
                    continue;
                }
                let sha = parts
                    .get(2)
                    .filter(|sha| !sha.is_empty())
                    .copied()
                    .unwrap_or(parts[0]);
                if commit_shas.as_ref().is_some_and(|shas| !shas.contains(sha)) {
                    continue;
                }
                let rank = |kind: &str| match kind {
                    "local" => 0,
                    "remote" => 1,
                    "tag" => 2,
                    _ => 3,
                };
                if refs.len() >= max || refs_bytes + name.len() + 80 > byte_cap {
                    if let Some(index) = refs
                        .iter()
                        .rposition(|reference: &GraphRef| rank(&reference.kind) > rank(kind))
                    {
                        let removed = refs.remove(index);
                        refs_bytes =
                            refs_bytes.saturating_sub(removed.name.len() + removed.sha.len());
                    }
                }
                if refs.len() >= max
                    || refs_bytes + name.len() + 80 > byte_cap
                    || (commit_shas.is_none()
                        && !search.is_empty()
                        && !name.to_lowercase().contains(&search))
                {
                    continue;
                }
                let sha = parts
                    .get(2)
                    .filter(|sha| !sha.is_empty())
                    .copied()
                    .unwrap_or(parts[0]);
                refs_bytes += name.len() + sha.len();
                refs.push(GraphRef {
                    name: name.into(),
                    kind: kind.into(),
                    sha: sha.into(),
                    ahead: git::tracking_count(parts.get(3).copied().unwrap_or(""), "ahead"),
                    behind: git::tracking_count(parts.get(3).copied().unwrap_or(""), "behind"),
                });
            }
            Ok((refs, branches, format!("{:x}", digest.finalize()), related))
        },
    )?;
    let mut related: Vec<String> = related
        .into_iter()
        .filter(|name| {
            related_source
                .as_ref()
                .is_none_or(|source| name.starts_with(&format!("refs/remotes/{source}/")))
        })
        .collect();
    related.sort();
    if related_only {
        refs.retain(|reference| {
            reference.kind != "remote"
                || related
                    .binary_search(&format!("refs/remotes/{}", reference.name))
                    .is_ok()
        });
    }
    let probe = |args: &[&str]| -> AppResult<String> {
        match bounded(root, &strings(args), 1024, Some(cancel)) {
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).trim().to_owned()),
            Err(error)
                if error
                    .params
                    .get("exitCode")
                    .is_some_and(|code| code == "1" || code == "128") =>
            {
                Ok(String::new())
            }
            Err(error) => Err(error),
        }
    };
    let state = probe(&[
        "rev-parse",
        "--quiet",
        "--revs-only",
        "HEAD",
        "--symbolic-full-name",
        "HEAD",
    ])?;
    let mut state = state.lines();
    let head = state.next().unwrap_or_default().to_owned();
    let branch = if head.is_empty() {
        git::attached_branch(root, Some(cancel))?.unwrap_or_default()
    } else {
        state
            .next()
            .and_then(|name| name.strip_prefix("refs/heads/"))
            .unwrap_or_default()
            .to_owned()
    };
    let snapshot = format!(
        "{:x}",
        Sha256::digest(format!("{head}\n{branch}\n{digest}\n{}", sources.join("\n")).as_bytes())
    );
    Ok(RefSnapshot {
        refs,
        branches,
        head,
        branch,
        snapshot,
        sources,
        related,
    })
}
/// Read a separator-delimited record while bounding even a pathological commit message.
pub(super) fn record<R: BufRead>(
    reader: &mut R,
    separator: u8,
    cap: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut value = Vec::new();
    loop {
        let buf = reader.fill_buf()?;
        if buf.is_empty() {
            return Ok(if value.is_empty() { None } else { Some(value) });
        }
        let end = buf.iter().position(|c| *c == separator);
        let count = end.unwrap_or(buf.len());
        let room = cap.saturating_sub(value.len());
        value.extend_from_slice(&buf[..count.min(room)]);
        reader.consume(count + usize::from(end.is_some()));
        if end.is_some() {
            return Ok(Some(value));
        }
    }
}
/// NUL-delimited fixed fields remain safe when commit messages contain arbitrary control characters.
fn walk(
    root: &str,
    args: &[String],
    query: &GraphQuery,
    refs: &[GraphRef],
    job: &Arc<GitReadJob>,
    count_only: bool,
    locate: Option<&str>,
    input: Option<&[u8]>,
) -> AppResult<(Vec<GraphCommit>, bool, usize)> {
    let mut command = query.command(root);
    command.args(args);
    let enough = Arc::new(AtomicBool::new(false));
    let done = enough.clone();
    let flag = job.clone();
    let search = query.search.to_lowercase();
    let target = locate.map(str::to_owned);
    let offset = query.offset;
    let limit = query.limit;
    let cap = profile(query.light).output_bytes;
    let mut tags = HashMap::<String, Vec<String>>::new();
    if !search.is_empty() {
        for reference in refs {
            tags.entry(reference.sha.clone())
                .or_default()
                .push(reference.name.to_lowercase());
        }
    }
    stream(
        &mut command,
        root,
        args,
        Some(&job.cancel),
        input,
        limits().read_timeout_seconds,
        enough,
        move |stdout| {
            let mut reader = BufReader::new(stdout);
            let mut result = Vec::new();
            let mut matched = 0usize;
            let mut bytes = 0;
            loop {
                let mut fields = Vec::new();
                for _ in 0..if search.is_empty() { 6 } else { 8 } {
                    let Some(field) = record(&mut reader, 0, GRAPH_PARENT_FIELD_BYTES)? else {
                        return Ok((result, false, matched));
                    };
                    fields.push(String::from_utf8_lossy(&field).into_owned());
                }
                fields[0] = fields[0].trim_start_matches('\n').to_owned();
                if flag.cancel.load(Ordering::Relaxed) {
                    return Ok((result, false, matched));
                }
                if !search.is_empty()
                    && !fields
                        .iter()
                        .any(|field| field.to_lowercase().contains(&search))
                    && !tags
                        .get(&fields[0])
                        .is_some_and(|names| names.iter().any(|name| name.contains(&search)))
                {
                    continue;
                }
                matched += 1;
                if target.as_ref().is_some_and(|sha| sha == &fields[0]) {
                    done.store(true, Ordering::Relaxed);
                    return Ok((vec![], true, matched - 1));
                }
                if count_only || matched <= offset {
                    continue;
                }
                if result.len() == limit
                    || bytes + fields.iter().take(6).map(String::len).sum::<usize>() > cap
                {
                    done.store(true, Ordering::Relaxed);
                    return Ok((result, true, matched));
                }
                bytes += fields.iter().take(6).map(String::len).sum::<usize>();
                let (parents, parents_truncated) = graph_parents(
                    &fields[1],
                    limits().graph.max_parents_per_commit,
                    fields[1].len() == GRAPH_PARENT_FIELD_BYTES,
                );
                result.push(GraphCommit {
                    sha: fields[0].clone(),
                    parents,
                    parents_truncated,
                    author: fields[2].chars().take(256).collect(),
                    email: fields[3].chars().take(256).collect(),
                    time: fields[4].parse().unwrap_or(0),
                    subject: fields[5].chars().take(4096).collect(),
                });
            }
        },
    )
}
#[tauri::command(async)]
pub fn git_graph_page(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    query: GraphQuery,
) -> AppResult<GraphPage> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    if !["all", "local", "current", "branch"].contains(&query.scope.as_str())
        || query.search.len() > 512
        || query.limit == 0
        || query.limit > profile(query.light).page
    {
        return Err(AppError::c("git.invalidQuery"));
    }
    let guard = read_job(&state, &window, &root, &request_id)?;
    read_graph_page(&root, query, &guard.job)
}
pub(super) fn read_graph_page(
    root: &str,
    query: GraphQuery,
    job: &Arc<GitReadJob>,
) -> AppResult<GraphPage> {
    let refs = read_refs(root, &query, &job.cancel, None)?;
    read_graph_page_with_refs(root, query, job, refs)
}

fn read_graph_page_with_refs(
    root: &str,
    mut query: GraphQuery,
    job: &Arc<GitReadJob>,
    metadata: RefSnapshot,
) -> AppResult<GraphPage> {
    let RefSnapshot {
        refs,
        branches,
        head,
        branch,
        snapshot,
        sources,
        related,
    } = metadata;
    let baseline = if query.scope == "branch" {
        query.branch.as_deref().and_then(|name| {
            refs.iter()
                .find(|reference| reference.kind == "local" && reference.name == name)
                .map(|reference| reference.sha.clone())
        })
    } else {
        (!head.is_empty()).then(|| head.clone())
    };
    if query.snapshot.as_ref().is_some_and(|old| old != &snapshot) {
        return Err(AppError::c("git.graphChanged"));
    }
    if head.is_empty() && refs.is_empty() {
        return Ok(GraphPage {
            commits: vec![],
            layout_seed: None,
            refs,
            branches,
            head,
            branch,
            baseline,
            snapshot,
            offset: query.offset,
            has_more: false,
            total: Some(0),
            sources,
        });
    }
    let args = graph_log_args(root, &query, &head, &branch, &sources, &job.cancel)?;
    let input = related.join("\n") + "\n";
    let input = (query.remote && query.related_remotes).then_some(input.as_bytes());
    let original_offset = query.offset;
    let total = if query.ascending {
        let count = if query.snapshot.is_some() {
            query.total
        } else {
            None
        };
        Some(if let Some(count) = count {
            count
        } else {
            if query.search.is_empty() {
                walk_revisions(root, &args, job, None, true, input)?.1
            } else {
                walk(root, &args, &query, &refs, job, true, None, input)?.2
            }
        })
    } else {
        None
    };
    let count = total.unwrap_or(0);
    if query.ascending {
        query.offset = count.saturating_sub(original_offset.saturating_add(query.limit));
        query.limit = query.limit.min(count.saturating_sub(original_offset));
    }
    let layout_seed = if query.include_layout_seed {
        let seed_count = query.offset;
        let max_bytes = profile(query.light).output_bytes / 4;
        if seed_count == 0 {
            Some(vec![])
        } else if !seed_may_fit(seed_count, max_bytes) {
            None
        } else {
            let mut seed_query = query.clone();
            seed_query.ascending = false;
            seed_query.offset = 0;
            seed_query.limit = seed_count;
            seed_query.total = None;
            seed_query.include_layout_seed = false;
            let (seed_commits, _, _) =
                walk(root, &args, &seed_query, &refs, job, false, None, input)?;
            if seed_commits.len() != seed_count {
                None
            } else {
                let mut bytes = 0usize;
                let mut seed = Vec::with_capacity(seed_count);
                let complete = seed_commits.into_iter().all(|commit| {
                    bytes = bytes.saturating_add(
                        commit.sha.len()
                            + commit.parents.iter().map(String::len).sum::<usize>()
                            + commit.parents.len() * 4
                            + SEED_ENTRY_OVERHEAD,
                    );
                    if bytes > max_bytes {
                        return false;
                    }
                    seed.push(GraphLayoutSeedCommit {
                        sha: commit.sha,
                        parents: commit.parents,
                        parents_truncated: commit.parents_truncated,
                    });
                    true
                });
                complete.then_some(seed)
            }
        }
    } else {
        None
    };
    let (mut commits, more, _) = if query.limit == 0 {
        (vec![], false, 0)
    } else {
        if query.search.is_empty() && query.pickaxe.is_none() {
            // Let Git skip object formatting for older commits; readers see only this page.
            let mut page_args = args.clone();
            page_args.insert(1, format!("--skip={}", query.offset));
            page_args.insert(2, format!("--max-count={}", query.limit + 1));
            query.offset = 0;
            walk(root, &page_args, &query, &refs, job, false, None, input)?
        } else {
            walk(root, &args, &query, &refs, job, false, None, input)?
        }
    };
    if query.ascending {
        commits.reverse();
    }
    let has_more = if query.ascending {
        original_offset.saturating_add(commits.len()) < count
    } else {
        more
    };
    let include_refs = query.snapshot.is_none();
    let decorations = if commits.is_empty() {
        vec![]
    } else {
        let shas = commits.iter().map(|commit| commit.sha.clone()).collect();
        let after = read_refs(root, &query, &job.cancel, Some(shas))?;
        if after.snapshot != snapshot {
            return Err(AppError::c("git.graphChanged"));
        }
        after.refs
    };
    Ok(GraphPage {
        commits,
        layout_seed,
        refs: decorations,
        branches: if include_refs { branches } else { vec![] },
        head,
        branch,
        baseline,
        snapshot,
        offset: original_offset,
        has_more,
        total,
        sources,
    })
}

fn graph_log_args(
    root: &str,
    query: &GraphQuery,
    head: &str,
    branch: &str,
    sources: &[String],
    cancel: &AtomicBool,
) -> AppResult<Vec<String>> {
    if let Some(source) = query
        .remote_source
        .as_ref()
        .filter(|value| !value.is_empty())
    {
        if source.len() > 1024 || source.contains(['*', '?', '[', ']', '\\']) {
            return Err(AppError::c("git.invalidQuery"));
        }
        bounded(
            root,
            &strings(&["check-ref-format", &format!("refs/remotes/{source}/x")]),
            1024,
            Some(cancel),
        )?;
    }
    let format = if query.search.is_empty() {
        "--format=%H%x00%P%x00%an%x00%ae%x00%ct%x00%s%x00"
    } else {
        "--format=%H%x00%P%x00%an%x00%ae%x00%ct%x00%s%x00%B%x00%D%x00"
    };
    let mut args = strings(&["log", "--date-order", "--no-show-signature", format]);
    if let Some(pickaxe) = &query.pickaxe {
        // Git's --skip counts revisions before pickaxe filtering. Skip *matches*
        // in walk instead, stopping at a single lookahead hit without counting history.
        args.extend(strings(&[
            "--no-textconv",
            "--no-ext-diff",
            "--no-patch",
            "--no-notes",
            "--find-renames=100%",
        ]));
        args.push(format!("--max-count={}", query.offset + query.limit + 1));
        args.push(pickaxe.clone());
    }
    if !query.search.is_empty() {
        args.extend(strings(&["--decorate=full", "--decorate-refs=refs/tags/*"]));
    }
    if query.scope == "branch" {
        let name = query
            .branch
            .as_ref()
            .filter(|name| !name.is_empty() && name.len() <= 1024)
            .ok_or_else(|| AppError::c("git.invalidBranch"))?;
        bounded(
            root,
            &strings(&["check-ref-format", &format!("refs/heads/{name}")]),
            1024,
            Some(cancel),
        )?;
        args.push(format!("refs/heads/{name}"));
    } else if query.scope == "current" {
        if head.is_empty() {
            return Err(AppError::c("git.noCommitToReset"));
        }
        args.push("HEAD".into());
        if branch.is_empty() {
            // Detached HEAD is an extra local tip; retain named local tips even after a restart.
            args.push("--branches".into());
        }
    } else {
        args.push("--branches".into());
        if query.scope == "all" {
            args.push("--tags".into());
            if query.remote_tags.unwrap_or(query.remote) {
                for source in sources {
                    if query
                        .remote_source
                        .as_ref()
                        .filter(|value| !value.is_empty())
                        .is_none_or(|selected| selected == source)
                    {
                        args.push(format!("--glob=refs/gitgt/remote-tags/{source}/*"));
                    }
                }
            }
            if query.remote {
                if query.related_remotes {
                    args.push("--stdin".into());
                } else {
                    args.push(
                        query
                            .remote_source
                            .as_ref()
                            .filter(|source| !source.is_empty())
                            .map(|source| format!("--remotes={source}/*"))
                            .unwrap_or_else(|| "--remotes".into()),
                    );
                }
            }
        }
        if branch.is_empty() && !head.is_empty() {
            args.push("HEAD".into());
        }
    }
    args.push("--".into());
    Ok(args)
}

/// Locate/count commit IDs without formatting author/message data for the entire history.
/// The revision selection and date ordering are identical to the corresponding log query.
fn walk_revisions(
    root: &str,
    log_args: &[String],
    job: &Arc<GitReadJob>,
    target: Option<&str>,
    count_all: bool,
    input: Option<&[u8]>,
) -> AppResult<(Option<usize>, usize)> {
    let mut args = strings(&["rev-list", "--date-order"]);
    args.extend(
        log_args
            .iter()
            .skip(4)
            .filter(|arg| !arg.starts_with("--decorate"))
            .cloned(),
    );
    let mut command = git_cmd(root);
    command.args(&args);
    let enough = Arc::new(AtomicBool::new(false));
    let done = enough.clone();
    let target = target.map(str::to_owned);
    let flag = job.clone();
    stream(
        &mut command,
        root,
        &args,
        Some(&job.cancel),
        input,
        limits().read_timeout_seconds,
        enough,
        move |stdout| {
            let mut reader = BufReader::new(stdout);
            let mut found = None;
            let mut count = 0;
            while let Some(line) = record(&mut reader, b'\n', 128)? {
                if flag.cancel.load(Ordering::Relaxed) {
                    break;
                }
                let sha = String::from_utf8_lossy(&line);
                if target.as_deref() == Some(sha.trim()) {
                    found = Some(count);
                    if !count_all {
                        done.store(true, Ordering::Relaxed);
                        return Ok((found, count + 1));
                    }
                }
                count += 1;
            }
            Ok((found, count))
        },
    )
}

pub(super) fn read_branch_tip(root: &str, name: &str, cancel: &AtomicBool) -> AppResult<String> {
    if name.is_empty() || name.len() > 1024 || name.chars().any(char::is_control) {
        return Err(AppError::c("git.invalidBranch"));
    }
    let reference = format!("refs/heads/{name}");
    bounded(
        root,
        &strings(&["check-ref-format", &reference]),
        1024,
        Some(cancel),
    )?;
    let bytes = bounded(
        root,
        &strings(&["rev-parse", "--verify", &format!("{reference}^{{commit}}")]),
        1024,
        Some(cancel),
    )?;
    let sha = String::from_utf8_lossy(&bytes).trim().to_owned();
    valid_sha(&sha)?;
    Ok(sha)
}
#[tauri::command(async)]
pub fn git_branch_tip(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    name: String,
    request_id: String,
    kind: Option<String>,
) -> AppResult<String> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    let guard = read_job(&state, &window, &root, &request_id)?;
    match kind.as_deref().unwrap_or("local") {
        "local" => read_branch_tip(&root, &name, &guard.job.cancel),
        "remote" => {
            if name.is_empty()
                || name.len() > 1024
                || name.starts_with('-')
                || name.chars().any(char::is_control)
            {
                return Err(AppError::c("git.invalidBranch"));
            }
            let reference = format!("refs/remotes/{name}");
            bounded(
                &root,
                &strings(&["check-ref-format", &reference]),
                1024,
                Some(&guard.job.cancel),
            )?;
            let bytes = bounded(
                &root,
                &strings(&["rev-parse", "--verify", &format!("{reference}^{{commit}}")]),
                1024,
                Some(&guard.job.cancel),
            )?;
            let sha = String::from_utf8_lossy(&bytes).trim().to_owned();
            valid_sha(&sha)?;
            Ok(sha)
        }
        _ => Err(AppError::c("git.invalidBranch")),
    }
}

/// Locate inside the exact active filter/order using a bounded streaming read. No history cache.
#[tauri::command(async)]
pub fn git_graph_locate(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    query: GraphQuery,
    sha: String,
) -> AppResult<Option<GraphPage>> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    if !["all", "local", "current", "branch"].contains(&query.scope.as_str())
        || query.search.len() > 512
        || query.limit == 0
        || query.limit > profile(query.light).page
        || ![40, 64].contains(&sha.len())
        || !sha.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(AppError::c("git.invalidQuery"));
    }
    let guard = read_job(&state, &window, &root, &request_id)?;
    locate_graph_page(&root, query, &sha, &guard.job)
}
fn locate_graph_page(
    root: &str,
    mut query: GraphQuery,
    sha: &str,
    job: &Arc<GitReadJob>,
) -> AppResult<Option<GraphPage>> {
    let metadata = read_refs(root, &query, &job.cancel, None)?;
    if metadata.head.is_empty() && metadata.refs.is_empty() {
        return Ok(None);
    }
    let args = graph_log_args(
        root,
        &query,
        &metadata.head,
        &metadata.branch,
        &metadata.sources,
        &job.cancel,
    )?;
    let input = metadata.related.join("\n") + "\n";
    let input = (query.remote && query.related_remotes).then_some(input.as_bytes());
    let (index, total) = if query.search.is_empty() {
        walk_revisions(root, &args, job, Some(sha), query.ascending, input)?
    } else {
        let (_, found, index) = walk(
            root,
            &args,
            &query,
            &metadata.refs,
            job,
            true,
            Some(sha),
            input,
        )?;
        let total = if found && query.ascending {
            walk(root, &args, &query, &metadata.refs, job, true, None, input)?.2
        } else {
            0
        };
        (found.then_some(index), total)
    };
    let Some(index) = index else {
        return Ok(None);
    };
    let index = if query.ascending {
        query.total = Some(total);
        total.saturating_sub(index + 1)
    } else {
        index
    };
    query.offset = index / query.limit * query.limit;
    query.snapshot = Some(metadata.snapshot.clone());
    let branches = metadata.branches.clone();
    let mut page = read_graph_page_with_refs(root, query, job, metadata)?;
    page.branches = branches;
    Ok(Some(page))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphDetail {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub time: i64,
    pub author_time: i64,
    pub committer: String,
    pub committer_email: String,
    pub subject: String,
    pub body: String,
    pub labels: Vec<GraphLabel>,
    pub labels_truncated: bool,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphLabel {
    pub name: String,
    pub kind: String,
}

/// Read every direct or peeled reference for one selected commit without retaining the full ref set.
fn graph_labels(root: &str, sha: &str, cancel: &AtomicBool) -> AppResult<(Vec<GraphLabel>, bool)> {
    let current_head = match bounded(
        root,
        &strings(&["rev-parse", "--verify", "HEAD"]),
        256,
        Some(cancel),
    ) {
        Ok(value) => String::from_utf8_lossy(&value)
            .trim()
            .eq_ignore_ascii_case(sha),
        Err(error)
            if error
                .params
                .get("exitCode")
                .is_some_and(|code| code == "1" || code == "128") =>
        {
            false
        }
        Err(error) => return Err(error),
    };
    let args = strings(&[
        "for-each-ref",
        "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(HEAD)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
        "refs/gitgt/remote-tags",
    ]);
    let mut command = git_cmd(root);
    command.args(&args);
    let sha = sha.to_owned();
    let max_refs = limits().normal.refs;
    let max_bytes = limits().normal.output_bytes;
    let (mut labels, truncated) = stream(
        &mut command,
        root,
        &args,
        Some(cancel),
        None,
        limits().read_timeout_seconds,
        Arc::new(AtomicBool::new(false)),
        move |stdout| {
            let mut reader = BufReader::new(stdout);
            let mut labels = Vec::new();
            let mut bytes = 0usize;
            let mut truncated = false;
            if current_head {
                labels.push((
                    GraphLabel {
                        name: "HEAD".into(),
                        kind: "head".into(),
                    },
                    false,
                ));
                bytes = 68;
            }
            while let Some(line) = record(&mut reader, b'\n', 16 * 1024)? {
                let text = String::from_utf8_lossy(&line);
                let parts: Vec<_> = text.split('\0').collect();
                if parts.len() < 3
                    || !(parts[1].eq_ignore_ascii_case(&sha) || parts[2].eq_ignore_ascii_case(&sha))
                {
                    continue;
                }
                let (kind, name) = if let Some(name) = parts[0].strip_prefix("refs/heads/") {
                    ("local", name)
                } else if let Some(name) = parts[0].strip_prefix("refs/remotes/") {
                    ("remote", name)
                } else if let Some(name) = parts[0].strip_prefix("refs/tags/") {
                    ("tag", name)
                } else if let Some(name) = parts[0].strip_prefix("refs/gitgt/remote-tags/") {
                    ("remote-tag", name)
                } else {
                    continue;
                };
                let size = name.len().saturating_add(kind.len()).saturating_add(64);
                if labels.len() >= max_refs || bytes.saturating_add(size) > max_bytes {
                    truncated = true;
                    continue;
                }
                bytes += size;
                labels.push((
                    GraphLabel {
                        name: name.into(),
                        kind: kind.into(),
                    },
                    parts.get(3).is_some_and(|value| value.trim() == "*"),
                ));
            }
            Ok((labels, truncated))
        },
    )?;
    labels.sort_by(|(left, left_current), (right, right_current)| {
        let rank = |label: &GraphLabel| match label.kind.as_str() {
            "head" => 0,
            "local" => 1,
            "remote" if label.name.ends_with("/HEAD") => 2,
            "remote" => 3,
            "tag" => 4,
            _ => 5,
        };
        rank(left)
            .cmp(&rank(right))
            .then_with(|| {
                if left.kind == "local" {
                    right_current.cmp(left_current)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok((
        labels.into_iter().map(|(label, _)| label).collect(),
        truncated,
    ))
}

#[tauri::command(async)]
pub fn git_graph_detail(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    sha: String,
    include_labels: Option<bool>,
) -> AppResult<GraphDetail> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    valid_sha(&sha)?;
    let guard = read_job(&state, &window, &root, &request_id)?;
    let cancel = &guard.job.cancel;
    let mut detail = read_graph_detail(&root, &sha, Some(cancel))?;
    if include_labels.unwrap_or(false) {
        (detail.labels, detail.labels_truncated) = graph_labels(&root, &sha, cancel)?;
    }
    Ok(detail)
}

pub(super) fn read_graph_detail(
    root: &str,
    sha: &str,
    cancel: Option<&AtomicBool>,
) -> AppResult<GraphDetail> {
    let data = bounded(
        root,
        &strings(&[
            "show",
            "--no-show-signature",
            "-s",
            "--format=%H%x00%P%x00%an%x00%ae%x00%ct%x00%at%x00%cn%x00%ce%x00%s%x00%b",
            sha,
            "--",
        ]),
        64 * 1024,
        cancel,
    )?;
    let text = String::from_utf8_lossy(&data);
    let parts: Vec<_> = text.splitn(10, '\0').collect();
    if parts.len() != 10 {
        return Err(AppError::c("git.readFailed"));
    }
    Ok(GraphDetail {
        sha: parts[0].into(),
        parents: parts[1].split_whitespace().map(String::from).collect(),
        author: parts[2].into(),
        email: parts[3].into(),
        time: parts[4].parse().unwrap_or(0),
        author_time: parts[5].parse().unwrap_or(0),
        committer: parts[6].into(),
        committer_email: parts[7].into(),
        subject: parts[8].into(),
        body: parts[9].trim_end().into(),
        labels: Vec::new(),
        labels_truncated: false,
    })
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphFiles {
    pub files: Vec<super::git::GitFile>,
    pub has_more: bool,
}
#[tauri::command(async)]
pub fn git_graph_files(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    sha: String,
    parent: Option<String>,
    offset: usize,
    limit: usize,
) -> AppResult<GraphFiles> {
    let root = state
        .authorize_window(window.label(), &root)?
        .to_string_lossy()
        .into_owned();
    valid_sha(&sha)?;
    if limit == 0 || limit > 200 {
        return Err(AppError::c("git.invalidQuery"));
    }
    let guard = read_job(&state, &window, &root, &request_id)?;
    let mut args = strings(&[
        "diff-tree",
        "--root",
        "--no-commit-id",
        "--name-status",
        "--find-renames=50%",
        "-l200",
        "-r",
        "-z",
    ]);
    if let Some(parent) = parent {
        valid_sha(&parent)?;
        args.push(parent);
    }
    args.push(sha);
    args.push("--".into());
    let mut command = git_cmd(&root);
    command.args(&args);
    let enough = Arc::new(AtomicBool::new(false));
    let done = enough.clone();
    let files = stream(
        &mut command,
        &root,
        &args,
        Some(&guard.job.cancel),
        None,
        limits().read_timeout_seconds,
        enough,
        move |stdout| {
            let mut reader = BufReader::new(stdout);
            let mut files = Vec::new();
            let mut seen = 0usize;
            while let Some(status) = record(&mut reader, 0, 32)? {
                let Some(path) = record(&mut reader, 0, 16 * 1024)? else {
                    break;
                };
                let renamed = matches!(status.first(), Some(b'R' | b'C'));
                let destination = if renamed {
                    record(&mut reader, 0, 16 * 1024)?
                } else {
                    None
                };
                if seen >= offset {
                    files.push(super::git::GitFile {
                        original_path: destination
                            .as_ref()
                            .map(|_| String::from_utf8_lossy(&path).into_owned()),
                        path: String::from_utf8_lossy(destination.as_ref().unwrap_or(&path))
                            .into_owned(),
                        status: String::from_utf8_lossy(&status[..1.min(status.len())])
                            .into_owned(),
                    });
                }
                seen += 1;
                if files.len() > limit {
                    done.store(true, Ordering::Relaxed);
                    break;
                }
            }
            Ok(files)
        },
    )?;
    let has_more = files.len() > limit;
    Ok(GraphFiles {
        files: files.into_iter().take(limit).collect(),
        has_more,
    })
}

fn batch_check_nul_unsupported(error: &AppError) -> bool {
    if !error.params.contains_key("exitCode") {
        return false;
    }
    error.params.get("message").is_some_and(|message| {
        let message = message.to_ascii_lowercase();
        (message.contains("unknown switch")
            || message.contains("unknown option")
            || message.contains("unrecognized option"))
            && message.contains('z')
    })
}

/// Check current and parent blob sizes in one process. NUL input keeps unusual Git paths intact.
fn graph_blob_sizes(
    root: &str,
    sha: &str,
    parent: Option<&str>,
    rel: &str,
    cancel: Option<&AtomicBool>,
) -> AppResult<Vec<Option<usize>>> {
    let specs: Vec<_> = std::iter::once(sha)
        .chain(parent)
        .map(|revision| format!("{revision}:{rel}"))
        .collect();
    let mut input = Vec::new();
    for spec in &specs {
        input.extend_from_slice(spec.as_bytes());
        input.push(0);
    }

    let args = strings(&[
        "cat-file",
        "--batch-check=%(objecttype) %(objectsize)",
        "-Z",
    ]);
    let mut command = git_cmd(root);
    command.args(&args);
    let output_cap = specs
        .iter()
        .map(|spec| spec.len().saturating_add(64))
        .fold(1024usize, usize::saturating_add)
        .min(64 * 1024);
    let output = match stream(
        &mut command,
        root,
        &args,
        cancel,
        Some(&input),
        limits().read_timeout_seconds,
        Arc::new(AtomicBool::new(false)),
        move |stdout| capped(stdout, output_cap),
    ) {
        Ok(output) => output,
        Err(error) if batch_check_nul_unsupported(&error) => {
            return std::iter::once(sha)
                .chain(parent)
                .map(|revision| {
                    super::git_images::object_size(revision, rel, |args, cap| {
                        bounded(root, &strings(args), cap, cancel)
                    })
                })
                .collect()
        }
        Err(error) => return Err(error),
    };

    let mut reader = Cursor::new(output);
    let mut sizes = Vec::with_capacity(specs.len());
    for spec in &specs {
        let entry = record(&mut reader, 0, spec.len().saturating_add(64))?
            .ok_or_else(|| AppError::c("git.readFailed"))?;
        let entry = String::from_utf8_lossy(&entry);
        if let Some(size) = entry.strip_prefix("blob ") {
            sizes.push(Some(
                size.parse().map_err(|_| AppError::c("git.readFailed"))?,
            ));
        } else if entry.starts_with("tree ")
            || entry.starts_with("commit ")
            || entry == format!("{spec} missing")
        {
            sizes.push(None);
        } else {
            return Err(AppError::c("git.readFailed"));
        }
    }
    Ok(sizes)
}

#[tauri::command(async)]
pub fn git_graph_diff(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    sha: String,
    parent: Option<String>,
    rel: String,
) -> AppResult<super::git::GitDiffFull> {
    let preview = super::git::preview_limits(window.app_handle());
    let root_path = state.authorize(&root)?;
    valid_sha(&sha)?;
    let abs = crate::state::resolve_in_root(&root_path, &rel)?;
    crate::state::assert_preview_inside(&root_path, &abs)?;
    let root = root_path.to_string_lossy().into_owned();
    let guard = read_job(&state, &window, &root, &request_id)?;
    if let Some(parent) = &parent {
        valid_sha(parent)?;
    }
    if graph_blob_sizes(
        &root,
        &sha,
        parent.as_deref(),
        &rel,
        Some(&guard.job.cancel),
    )?
    .into_iter()
    .flatten()
    .any(|size| size > profile(false).output_bytes)
    {
        return Ok(super::git::GitDiffFull {
            patch: String::new(),
            binary: false,
            truncated: true,
        });
    }
    let mut args = strings(&[
        "--no-literal-pathspecs",
        "show",
        "--format=",
        "--no-show-signature",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-renames",
        "-U3",
    ]);
    if let Some(parent) = parent {
        valid_sha(&parent)?;
        args = strings(&[
            "--no-literal-pathspecs",
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "-U3",
            &parent,
        ]);
    }
    args.extend([sha, "--".into()]);
    args.extend(git::file_pathspecs(&rel));
    let bytes = match bounded(&root, &args, preview.bytes, Some(&guard.job.cancel)) {
        Ok(bytes) => bytes,
        Err(error) if error.code == "git.outputLimit" => {
            return Ok(super::git::GitDiffFull {
                patch: String::new(),
                binary: false,
                truncated: true,
            })
        }
        Err(error) => return Err(error),
    };
    let patch = String::from_utf8_lossy(&bytes).into_owned();
    if super::git::preview_too_large(&patch, &preview) {
        return Ok(super::git::GitDiffFull {
            patch: String::new(),
            binary: false,
            truncated: true,
        });
    }
    let binary = patch.lines().any(|line| line.starts_with("Binary files"));
    Ok(super::git::GitDiffFull {
        patch,
        binary,
        truncated: false,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileBlame {
    pub lines: Vec<String>,
    pub ranges: Vec<super::blame::BlameRange>,
    pub truncated: bool,
}
#[tauri::command(async)]
pub fn git_graph_blame(
    state: State<'_, AppState>,
    window: Window,
    root: String,
    request_id: String,
    sha: Option<String>,
    rel: String,
    light: bool,
    staged: Option<bool>,
) -> AppResult<FileBlame> {
    let root_path = state.authorize(&root)?;
    let abs = crate::state::resolve_in_root(&root_path, &rel)?;
    crate::state::assert_preview_inside(&root_path, &abs)?;
    let root = root_path.to_string_lossy().into_owned();
    let guard = read_job(&state, &window, &root, &request_id)?;
    let max = if light { 1500 } else { 3000 };
    let data = if let Some(ref sha) = sha {
        valid_sha(sha)?;
        bounded(
            &root,
            &strings(&["cat-file", "blob", &format!("{sha}:{rel}")]),
            1024 * 1024,
            Some(&guard.job.cancel),
        )?
    } else if staged.unwrap_or(false) {
        bounded(
            &root,
            &strings(&["cat-file", "blob", &format!(":{rel}")]),
            1024 * 1024,
            Some(&guard.job.cancel),
        )?
    } else {
        if std::fs::metadata(&abs)?.len() > 1024 * 1024 {
            return Err(AppError::c("git.outputLimit"));
        }
        std::fs::read(&abs)?
    };
    if data.contains(&0) {
        return Err(AppError::c("git.linesUnsupported"));
    }
    let text = String::from_utf8_lossy(&data);
    let lines: Vec<_> = text.lines().take(max + 1).map(String::from).collect();
    let truncated = lines.len() > max;
    let lines: Vec<_> = lines.into_iter().take(max).collect();
    if lines.is_empty() {
        return Ok(FileBlame {
            lines,
            ranges: vec![],
            truncated,
        });
    }
    if sha.is_none() {
        let has_head =
            super::git::run_text_with_timeout(&root, &["rev-parse", "--verify", "HEAD"])?.0;
        let tracked = super::git::run_text_with_timeout(
            &root,
            &[
                "--literal-pathspecs",
                "ls-files",
                "--error-unmatch",
                "--",
                &rel,
            ],
        )?
        .0;
        if !has_head || !tracked {
            let ranges = vec![super::blame::BlameRange {
                start_line: 1,
                line_count: lines.len() as u32,
                orig_line: 1,
                orig_path: rel,
                sha: "0".repeat(40),
                author: String::new(),
                author_email: String::new(),
                author_time: 0,
                summary: String::new(),
                uncommitted: true,
                previous_sha: None,
                previous_path: None,
            }];
            return Ok(FileBlame {
                lines,
                ranges,
                truncated,
            });
        }
    }
    let mut args = strings(&[
        "--literal-pathspecs",
        "blame",
        "--line-porcelain",
        "-L",
        &format!("1,{}", lines.len()),
    ]);
    if let Some(sha) = sha {
        args.push(sha);
    } else if staged.unwrap_or(false) {
        args.extend(["--contents".into(), "-".into()]);
    }
    args.extend(["--".into(), rel.clone()]);
    let raw = if staged.unwrap_or(false) {
        let mut command = git_cmd(&root);
        command.args(&args);
        run_command(
            &mut command,
            &root,
            &args,
            2 * 1024 * 1024,
            Some(&guard.job.cancel),
            Some(&data),
        )?
    } else {
        bounded(&root, &args, 2 * 1024 * 1024, Some(&guard.job.cancel))?
    };
    let (_, ranges) = super::blame::parse_blame_porcelain(&String::from_utf8_lossy(&raw), &rel);
    Ok(FileBlame {
        lines,
        ranges,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn early_cancellation_is_once_per_window_and_request_even_when_repeated() {
        let state = AppState::default();
        for prefix in ["merge-preview:", "code-search:", "preview:", ""] {
            let id = format!("{prefix}{}", uuid::Uuid::new_v4());
            for _ in 0..2 {
                state.git_reads.lock().cancel("one", id.clone());
            }
            let other = register_for_owner(&state, "two", "/repo", &id).unwrap();
            let next =
                register_for_owner(&state, "one", "/repo", &uuid::Uuid::new_v4().to_string())
                    .unwrap();
            assert!(matches!(
                register_for_owner(&state, "one", "/repo", &id),
                Err(error) if error.code == "git.readCancelled"
            ));
            let active = register_for_owner(&state, "one", "/repo", &id).unwrap();
            state.git_reads.lock().cancel("one", id.clone());
            assert!(active.job.cancel.load(Ordering::Relaxed));
            assert!(!other.job.cancel.load(Ordering::Relaxed));
            assert!(!next.job.cancel.load(Ordering::Relaxed));
            let replacement = register_for_owner(&state, "one", "/repo", &id).unwrap();
            drop(active);
            assert!(!replacement.job.cancel.load(Ordering::Relaxed));
            state.git_reads.lock().cancel("one", id);
            assert!(replacement.job.cancel.load(Ordering::Relaxed));
        }
        assert!(state.git_reads.lock().active.is_empty());
    }

    #[test]
    fn unmatched_cancels_expire_stay_bounded_and_ignore_reusable_ids() {
        let state = AppState::default();
        let id = |i: usize| format!("merge-preview:{}", uuid::Uuid::from_u128(i as u128));
        {
            let mut reads = state.git_reads.lock();
            for i in 0..=EARLY_CANCEL_LIMIT {
                reads.cancel("one", id(i));
            }
            reads.cancel("one", "legacy".into());
            assert_eq!(reads.cancelled.len(), EARLY_CANCEL_LIMIT);
            reads.cancelled.front_mut().unwrap().0 -=
                Duration::from_secs(limits().read_timeout_seconds);
        }
        for allowed in [id(0), id(1), "legacy".into()] {
            assert!(register_for_owner(&state, "one", "/repo", &allowed).is_ok());
        }
        assert!(matches!(
            register_for_owner(&state, "one", "/repo", &id(2)),
            Err(error) if error.code == "git.readCancelled"
        ));
    }

    #[test]
    fn silent_and_recorded_reads_deliver_the_same_stream_with_only_a_bounded_history_prefix() {
        let limit = super::super::git_command_history::capture_limit();
        for size in [0, 1, limit, limit * 2 + 1] {
            let input: Vec<_> = (0..size).map(|i| i as u8).collect();
            for record in [false, true] {
                let (output, captured) = read_stdout(input.as_slice(), record, |mut reader| {
                    let mut output = Vec::new();
                    reader.read_to_end(&mut output)?;
                    Ok(output)
                });
                assert_eq!(output.unwrap(), input);
                assert_eq!(captured, input[..if record { size.min(limit) } else { 0 }]);
            }
        }
    }

    #[test]
    fn seed_preflight_rejects_only_impossible_sizes() {
        for count in [1, 200, MAX_GRAPH_LAYOUT_SEED_COMMITS] {
            let minimum = count * (40 + SEED_ENTRY_OVERHEAD);
            assert!(seed_may_fit(count, minimum));
            assert!(!seed_may_fit(count, minimum - 1));
        }
        assert!(!seed_may_fit(usize::MAX, usize::MAX));
    }

    #[test]
    fn trace2_hook_detection_is_bounded_and_keeps_hook_output() {
        let input = concat!(
            "{\"event\":\"child_start\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":7,\"child_class\":\"hook\",\"hook_name\":\"commit-msg\"}\n",
            "CUSTOM_HOOK_FAILURE\n",
            "{\"event\":\"child_exit\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":7,\"code\":1}\n",
        );
        let captured = capture_trace_with_hooks(Cursor::new(input.as_bytes()), 128).unwrap();
        assert!(captured.failed_hook);
        assert_eq!(captured.output, b"CUSTOM_HOOK_FAILURE\n");
    }
    #[test]
    fn incomplete_hook_exit_is_not_proof_of_failure() {
        let input = concat!(
            r#"{"event":"child_start","sid":"session","time":"now","file":"git","child_id":3,"child_class":"hook","hook_name":"pre-push"}"#,
            "\n",
            r#"{"event":"child_exit","sid":"session","time":"now","file":"git","child_id":3}"#
        );
        assert!(
            !capture_trace_with_hooks(Cursor::new(input.as_bytes()), 128)
                .unwrap()
                .failed_hook
        );
    }
    #[test]
    fn ignored_post_commit_hook_failure_does_not_offer_continue_bypass() {
        let input = concat!(
            "{\"event\":\"child_start\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":3,\"child_class\":\"hook\",\"hook_name\":\"post-commit\"}\n",
            "POST_HOOK_OUTPUT\n",
            "{\"event\":\"child_exit\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":3,\"code\":1}\n",
        );
        let captured = capture_trace_with_hooks(Cursor::new(input.as_bytes()), 128).unwrap();
        assert!(!captured.failed_hook);
        assert_eq!(captured.output, b"POST_HOOK_OUTPUT\n");
    }
    #[test]
    fn reference_transaction_only_blocks_on_prepared_phase() {
        let prepared = concat!(
            "{\"event\":\"child_start\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":4,\"child_class\":\"hook\",\"hook_name\":\"reference-transaction\",\"argv\":[\"hooks/reference-transaction\",\"prepared\"]}\n",
            "CUSTOM_HOOK_FAILURE\n",
            "{\"event\":\"child_exit\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":4,\"code\":1}\n",
        );
        let committed = concat!(
            "{\"event\":\"child_start\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":5,\"child_class\":\"hook\",\"hook_name\":\"reference-transaction\",\"argv\":[\"hooks/reference-transaction\",\"committed\"]}\n",
            "NOT_A_BLOCKING_HOOK_FAILURE\n",
            "{\"event\":\"child_exit\",\"sid\":\"session\",\"time\":\"now\",\"file\":\"run-command.c\",\"child_id\":5,\"code\":1}\n",
        );
        let captured = capture_trace_with_hooks(Cursor::new(prepared.as_bytes()), 128).unwrap();
        assert!(captured.failed_hook);
        assert_eq!(captured.output, b"CUSTOM_HOOK_FAILURE\n");

        let captured = capture_trace_with_hooks(Cursor::new(committed.as_bytes()), 128).unwrap();
        assert!(!captured.failed_hook);
        assert_eq!(captured.output, b"NOT_A_BLOCKING_HOOK_FAILURE\n");
    }
    #[test]
    fn graph_parent_budget_keeps_a_complete_prefix_and_reports_omitted_edges() {
        let limit = limits().graph.max_parents_per_commit;
        let parents = (0..limit)
            .map(|index| format!("parent-{index}"))
            .collect::<Vec<_>>();
        let complete = parents.join(" ");
        let (parsed, truncated) = graph_parents(&complete, limit, false);
        assert_eq!(parsed, parents);
        assert!(!truncated);

        let excessive = format!("{complete} omitted-parent");
        let (parsed, truncated) = graph_parents(&excessive, limit, false);
        assert_eq!(parsed, parents);
        assert!(truncated);

        let (parsed, truncated) = graph_parents(&complete, limit, true);
        assert_eq!(parsed, parents);
        assert!(truncated);
    }
    #[test]
    fn records_bound_large_messages_and_continue_after_them() {
        let mut input = std::io::Cursor::new(b"abcdefgh\x1exy\x1e".to_vec());
        assert_eq!(record(&mut input, 0x1e, 3).unwrap(), Some(b"abc".to_vec()));
        assert_eq!(record(&mut input, 0x1e, 3).unwrap(), Some(b"xy".to_vec()));
        assert_eq!(record(&mut input, 0x1e, 3).unwrap(), None);
    }
    #[test]
    fn graph_blob_size_preflight_batches_revisions_and_preserves_unusual_paths() {
        let repo = super::super::git_test_repo::TestRepo::new();
        let modified_path = "src/unusual name.txt";
        let added_path = "added file.txt";
        repo.write("src", "old file");
        let file = repo.commit("file");
        std::fs::remove_file(repo.root.join("src")).unwrap();
        std::fs::create_dir_all(repo.root.join("src")).unwrap();
        repo.write(modified_path, "old");
        repo.write("removed.txt", "gone");
        let parent = repo.commit("parent");

        let large = "x".repeat(profile(false).output_bytes.saturating_add(1));
        repo.write(modified_path, &large);
        repo.write(added_path, "new");
        repo.git(&["rm", "removed.txt"]);
        let current = repo.commit("change file set");
        let cancel = AtomicBool::new(false);
        assert_eq!(
            graph_blob_sizes(repo.path(), &parent, Some(&file), "src", Some(&cancel)).unwrap(),
            vec![None, Some("old file".len())]
        );

        let modified = graph_blob_sizes(
            repo.path(),
            &current,
            Some(&parent),
            modified_path,
            Some(&cancel),
        )
        .unwrap();
        assert_eq!(modified, vec![Some(large.len()), Some("old".len())]);
        assert!(modified
            .iter()
            .flatten()
            .any(|size| *size > profile(false).output_bytes));
        assert_eq!(
            graph_blob_sizes(
                repo.path(),
                &current,
                Some(&parent),
                added_path,
                Some(&cancel),
            )
            .unwrap(),
            vec![Some("new".len()), None]
        );
        assert_eq!(
            graph_blob_sizes(
                repo.path(),
                &current,
                Some(&parent),
                "removed.txt",
                Some(&cancel),
            )
            .unwrap(),
            vec![None, Some("gone".len())]
        );
    }
    #[test]
    fn batch_check_falls_back_only_when_git_does_not_support_nul_mode() {
        let args = strings(&[
            "cat-file",
            "--batch-check=%(objecttype) %(objectsize)",
            "-Z",
        ]);
        let unsupported = AppError::git("repo", &args, Some(129), "error: unknown switch 'Z'");
        assert!(batch_check_nul_unsupported(&unsupported));
        let invalid_object = AppError::git("repo", &args, Some(128), "fatal: bad object");
        assert!(!batch_check_nul_unsupported(&invalid_object));
    }
    #[test]
    fn revisions_never_accept_options_or_path_expressions() {
        assert!(valid_sha(&"a".repeat(40)).is_ok());
        assert!(valid_sha(&"b".repeat(64)).is_ok());
        for value in ["HEAD", "-c", "../config", "HEAD:secret", "abcd"] {
            assert!(valid_sha(value).is_err());
        }
    }
    fn query(scope: &str) -> GraphQuery {
        GraphQuery {
            pickaxe: None,
            scope: scope.into(),
            remote_source: None,
            related_remotes: false,
            remote_tags: None,
            branch: None,
            total: None,
            remote: false,
            ascending: false,
            search: String::new(),
            offset: 0,
            limit: 2,
            snapshot: None,
            light: true,
            include_layout_seed: false,
        }
    }
    #[test]
    fn branch_tip_resolves_a_full_commit_without_changing_legacy_short_ids() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "first");
        let first = repo.commit("first");
        repo.git(&["branch", "topic"]);
        let cancel = AtomicBool::new(false);
        assert_eq!(
            read_branch_tip(repo.path(), "topic", &cancel).unwrap(),
            first
        );
        assert!(
            repo.git(&[
                "for-each-ref",
                "--format=%(objectname:short)",
                "refs/heads/topic"
            ])
            .trim()
            .len()
                < first.len()
        );
        for value in ["../bad", "main^{commit}", "-c", "bad\nref"] {
            assert!(read_branch_tip(repo.path(), value, &cancel).is_err());
        }
    }
    #[test]
    fn locate_keeps_query_filters_and_order_and_finds_nonresident_commits() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "first");
        let first = repo.commit("first message");
        repo.git(&["branch", "old-tip"]);
        repo.write("a", "second");
        repo.commit("second message");
        repo.write("a", "third");
        let last = repo.commit("third message");
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let page = locate_graph_page(repo.path(), query("all"), &first, &job)
            .unwrap()
            .unwrap();
        assert_eq!(page.offset, 2);
        assert_eq!(page.commits[0].sha, first);
        let mut request = query("all");
        request.ascending = true;
        let page = locate_graph_page(repo.path(), request, &last, &job)
            .unwrap()
            .unwrap();
        assert_eq!(page.offset, 2);
        assert_eq!(page.commits[0].sha, last);
        let mut request = query("all");
        request.search = "third message".into();
        assert!(locate_graph_page(repo.path(), request, &first, &job)
            .unwrap()
            .is_none());
        let mut request = query("branch");
        request.branch = Some("old-tip".into());
        assert!(locate_graph_page(repo.path(), request, &last, &job)
            .unwrap()
            .is_none());
        assert_eq!(
            repo.git(&["symbolic-ref", "--short", "HEAD"]).trim(),
            "main"
        );
        repo.git(&["switch", "--detach", &first]);
        for ascending in [false, true] {
            let mut request = query("current");
            request.ascending = ascending;
            let page = locate_graph_page(repo.path(), request, &first, &job)
                .unwrap()
                .unwrap();
            assert_eq!(page.head, first);
            assert!(page.branch.is_empty());
            assert_eq!(page.commits[0].sha, first);
            assert_eq!(page.offset, if ascending { 0 } else { 2 });
        }
    }
    #[test]
    fn locate_finds_the_main_worktree_branch_from_a_linked_worktree() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let base = repo.commit("base");
        repo.git(&["branch", "feature", &base]);
        repo.write("a", "main tip");
        let main_tip = repo.commit("main tip");
        let worktree = std::env::temp_dir().join(format!(
            "gitgt-worktree-locate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let worktree_path = worktree.to_string_lossy().into_owned();
        repo.git(&["worktree", "add", "--quiet", &worktree_path, "feature"]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: worktree_path.clone(),
            cancel: AtomicBool::new(false),
        });

        for ascending in [false, true] {
            let mut current = query("current");
            current.ascending = ascending;
            assert!(
                locate_graph_page(&worktree_path, current.clone(), &main_tip, &job)
                    .unwrap()
                    .is_none()
            );

            let mut feature = query("branch");
            feature.branch = Some("feature".into());
            feature.ascending = ascending;
            assert!(locate_graph_page(&worktree_path, feature, &main_tip, &job)
                .unwrap()
                .is_none());
            let current_page = locate_graph_page(&worktree_path, current, &base, &job)
                .unwrap()
                .unwrap();
            assert_eq!(current_page.head, base);
            assert_eq!(current_page.branch, "feature");
            assert_eq!(current_page.commits[0].sha, base);

            let mut all = query("all");
            all.ascending = ascending;
            let page = locate_graph_page(&worktree_path, all, &main_tip, &job)
                .unwrap()
                .unwrap();
            assert_eq!(page.head, base);
            assert_eq!(page.branch, "feature");
            assert!(page.commits.iter().any(|commit| commit.sha == main_tip));
            assert_eq!(
                if ascending {
                    page.commits.last().map(|commit| commit.sha.as_str())
                } else {
                    page.commits.first().map(|commit| commit.sha.as_str())
                },
                Some(main_tip.as_str())
            );
        }
        assert_eq!(
            read_branch_tip(&worktree_path, "main", &job.cancel).unwrap(),
            main_tip
        );

        repo.git(&["worktree", "remove", &worktree_path]);
    }
    #[test]
    fn sha_only_location_and_native_paging_match_git_order_through_merges() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("base", "base");
        repo.commit("base");
        repo.git(&["checkout", "-qb", "topic"]);
        for i in 0..5 {
            repo.write("topic", &i.to_string());
            repo.commit(&format!("topic {i}"));
        }
        repo.git(&["checkout", "-q", "main"]);
        for i in 0..5 {
            repo.write("main", &i.to_string());
            repo.commit(&format!("main {i}"));
        }
        repo.git(&["merge", "--no-ff", "-m", "merge topic", "topic"]);
        let ordered: Vec<String> = repo
            .git(&["log", "--date-order", "--format=%H", "--branches", "--"])
            .lines()
            .map(str::to_owned)
            .collect();
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        for ascending in [false, true] {
            let expected: Vec<_> = if ascending {
                ordered.iter().rev().cloned().collect()
            } else {
                ordered.clone()
            };
            for (index, sha) in expected.iter().enumerate() {
                let mut request = query("local");
                request.ascending = ascending;
                let located = locate_graph_page(repo.path(), request, sha, &job)
                    .unwrap()
                    .unwrap();
                assert_eq!(located.offset, index / 2 * 2);
                assert_eq!(located.commits[index % 2].sha, *sha);
                assert_eq!(
                    located
                        .commits
                        .iter()
                        .map(|commit| commit.sha.clone())
                        .collect::<Vec<_>>(),
                    expected[located.offset..(located.offset + 2).min(expected.len())]
                );
            }
        }
        let metadata = read_refs(repo.path(), &query("local"), &job.cancel, None).unwrap();
        repo.git(&[
            "remote",
            "add",
            "origin",
            "https://example.invalid/demo.git",
        ]);
        assert!(read_graph_page_with_refs(repo.path(), query("local"), &job, metadata).is_err());
    }
    #[test]
    fn history_scopes_pages_search_and_reverse_use_real_git() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "one");
        let first = repo.commit("first");
        repo.git(&["branch", "feature"]);
        repo.write("a", "two");
        repo.commit("second");
        repo.write("a", "three");
        let last = repo.commit("third with control \u{1e} text");
        repo.git(&["tag", "release-one", &first]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let page = read_graph_page(repo.path(), query("local"), &job).unwrap();
        assert_eq!(page.commits[0].sha, last);
        assert_eq!(page.commits.len(), 2);
        assert!(page.has_more);
        assert!(page.branches.contains(&"feature".into()));
        let mut single = query("branch");
        single.branch = Some("feature".into());
        assert_eq!(
            read_graph_page(repo.path(), single, &job).unwrap().commits[0].sha,
            first
        );
        let mut ascending = query("local");
        ascending.ascending = true;
        let page = read_graph_page(repo.path(), ascending, &job).unwrap();
        assert_eq!(page.commits[0].sha, first);
        assert!(page.has_more);
        let mut next = query("local");
        next.ascending = true;
        next.offset = 2;
        next.snapshot = Some(page.snapshot);
        next.total = page.total;
        let page = read_graph_page(repo.path(), next, &job).unwrap();
        assert_eq!(page.commits[0].sha, last);
        assert!(page.refs.iter().all(|reference| reference.sha == last));
        assert!(page.branches.is_empty());
        assert!(!page.has_more);
        let mut search = query("all");
        search.search = "release-one".into();
        assert_eq!(
            read_graph_page(repo.path(), search, &job).unwrap().commits[0].sha,
            first
        );
    }
    #[test]
    fn graph_pages_return_the_exact_newest_first_lane_seed_for_middle_windows() {
        let repo = super::super::git_test_repo::TestRepo::new();
        for index in 0..5 {
            repo.write("a", &index.to_string());
            repo.commit(&format!("commit {index}"));
        }
        let ordered: Vec<String> = repo
            .git(&["log", "--date-order", "--format=%H", "--all"])
            .lines()
            .map(str::to_owned)
            .collect();
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });

        let mut middle = query("all");
        middle.offset = 2;
        middle.include_layout_seed = true;
        let page = read_graph_page(repo.path(), middle, &job).unwrap();
        assert_eq!(page.commits[0].sha, ordered[2]);
        assert_eq!(
            page.layout_seed
                .unwrap()
                .into_iter()
                .map(|commit| commit.sha)
                .collect::<Vec<_>>(),
            ordered[..2]
        );

        let mut oldest = query("all");
        oldest.ascending = true;
        oldest.include_layout_seed = true;
        let page = read_graph_page(repo.path(), oldest, &job).unwrap();
        assert_eq!(page.commits[0].sha, ordered[4]);
        assert_eq!(
            page.layout_seed
                .unwrap()
                .into_iter()
                .map(|commit| commit.sha)
                .collect::<Vec<_>>(),
            ordered[..3]
        );
    }
    #[test]
    fn excessive_remote_refs_do_not_prevent_local_branch_filtering() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "one");
        let sha = repo.commit("base");
        let input = (0..2100)
            .map(|index| format!("update refs/remotes/origin/branch-{index} {sha}\n"))
            .collect::<String>();
        let args = strings(&["update-ref", "--stdin"]);
        let mut command = git_cmd(repo.path());
        command.args(&args);
        run_command(
            &mut command,
            repo.path(),
            &args,
            1024,
            None,
            Some(input.as_bytes()),
        )
        .unwrap();
        repo.git(&["pack-refs", "--all"]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let page = read_refs(repo.path(), &query("local"), &job.cancel, None).unwrap();
        assert_eq!(page.branches, vec!["main"]);
        assert!(page.refs.len() <= profile(true).refs);
    }
    #[test]
    fn page_decorations_find_recent_tags_beyond_the_global_ref_limit() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "one");
        let first = repo.commit("base");
        repo.write("a", "two");
        let latest = repo.commit("latest");
        let input = (0..2100)
            .map(|index| format!("update refs/tags/old-{index:04} {first}\n"))
            .chain(std::iter::once(format!(
                "update refs/tags/z-recent {latest}\n"
            )))
            .collect::<String>();
        let args = strings(&["update-ref", "--stdin"]);
        let mut command = git_cmd(repo.path());
        command.args(&args);
        run_command(
            &mut command,
            repo.path(),
            &args,
            1024,
            None,
            Some(input.as_bytes()),
        )
        .unwrap();
        repo.git(&["pack-refs", "--all"]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let mut request = query("all");
        request.limit = 1;
        let page = read_refs(
            repo.path(),
            &request,
            &job.cancel,
            Some(HashSet::from([latest.clone()])),
        )
        .unwrap();
        assert!(page
            .refs
            .iter()
            .any(|reference| reference.name == "z-recent" && reference.sha == latest));
    }
    #[test]
    fn cancellation_and_process_helpers_are_reaped() {
        let cancel = AtomicBool::new(true);
        let args = strings(&["--version"]);
        assert_eq!(
            bounded(".", &args, 1024, Some(&cancel)).unwrap_err().code,
            "git.readCancelled"
        );
        #[cfg(unix)]
        {
            let mut command = crate::proc::command("sh");
            command.args(["-c", "sleep 30 & wait"]);
            let start = Instant::now();
            assert_eq!(
                run_command_timeout(&mut command, "", &strings(&[]), 1024, None, None, 1)
                    .unwrap_err()
                    .code,
                "git.readTimeout"
            );
            assert!(start.elapsed() < Duration::from_secs(3));
        }
    }
    #[test]
    fn source_filter_keeps_local_tips_and_detached_current_keeps_previous_branch() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let base = repo.commit("base");
        repo.write("a", "local");
        let local = repo.commit("local");
        repo.git(&["switch", "--detach", &base]);
        repo.write("a", "origin");
        let origin = repo.commit("origin");
        repo.git(&["update-ref", "refs/remotes/origin/topic", &origin]);
        repo.git(&["switch", "--detach", &base]);
        repo.write("a", "upstream");
        let upstream = repo.commit("upstream");
        repo.git(&["update-ref", "refs/remotes/upstream/topic", &upstream]);
        repo.git(&["switch", "main"]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let mut selected = query("all");
        selected.remote = true;
        selected.light = false;
        selected.limit = 200;
        selected.remote_source = Some("origin".into());
        let result = read_graph_page(repo.path(), selected, &job).unwrap();
        assert!(result.commits.iter().any(|commit| commit.sha == local));
        assert!(result.commits.iter().any(|commit| commit.sha == origin));
        assert!(!result.commits.iter().any(|commit| commit.sha == upstream));
        assert!(!result
            .refs
            .iter()
            .any(|reference| reference.name.starts_with("upstream/")));
        repo.git(&["switch", "--detach", &base]);
        let mut current = query("current");
        current.branch = Some("main".into());
        current.limit = 100;
        let result = read_graph_page(repo.path(), current, &job).unwrap();
        assert_eq!(result.head, base);
        assert!(result.commits.iter().any(|commit| commit.sha == local));
        assert!(result.refs.iter().any(|reference| reference.name == "main"));
    }
    #[test]
    fn mutation_output_truncates_but_complete_fingerprints_do_not() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        repo.commit("base");
        let output = "long commit text ".repeat(10000);
        repo.write(".git/message.txt", &output);
        repo.git(&["commit", "--allow-empty", "-F", ".git/message.txt"]);
        let args = strings(&["log", "-1", "--format=%B"]);
        let mut command = git_cmd(repo.path());
        command.args(&args);
        let retained = run_mutation_timeout(&mut command, repo.path(), &args, None, 30).unwrap();
        assert_eq!(retained.len(), limits().mutation_log_bytes);
        assert!(bounded(repo.path(), &args, limits().mutation_log_bytes, None).is_err());
        let digest = hash_output(repo.path(), &args).unwrap();
        assert_eq!(
            digest.as_slice(),
            Sha256::digest(repo.git(&["log", "-1", "--format=%B"]).as_bytes()).as_slice()
        );
    }
    #[test]
    fn remote_tag_sources_remain_distinct_and_unconfigured_caches_are_excluded() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let sha = repo.commit("base");
        repo.git(&["remote", "add", "origin", repo.path()]);
        repo.git(&["remote", "add", "gitlab", repo.path()]);
        repo.git(&["tag", "v1"]);
        for source in ["origin", "gitlab", "removed"] {
            repo.git(&[
                "update-ref",
                &format!("refs/gitgt/remote-tags/{source}/v1"),
                &sha,
            ]);
        }
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let mut all = query("all");
        all.remote = true;
        all.light = false;
        all.limit = 200;
        let result = read_graph_page(repo.path(), all, &job).unwrap();
        assert!(result
            .refs
            .iter()
            .any(|reference| reference.kind == "tag" && reference.name == "v1"));
        assert!(result
            .refs
            .iter()
            .any(|reference| reference.kind == "remote-tag" && reference.name == "origin/v1"));
        assert!(result
            .refs
            .iter()
            .any(|reference| reference.kind == "remote-tag" && reference.name == "gitlab/v1"));
        assert!(!result
            .refs
            .iter()
            .any(|reference| reference.name == "removed/v1"));
        let mut origin = query("all");
        origin.remote = true;
        origin.remote_source = Some("origin".into());
        let result = read_graph_page(repo.path(), origin, &job).unwrap();
        assert!(result
            .refs
            .iter()
            .any(|reference| reference.kind == "tag" && reference.name == "v1"));
        assert!(!result
            .refs
            .iter()
            .any(|reference| reference.name == "gitlab/v1"));
    }
    #[test]
    fn related_remote_scope_walks_only_tracked_tips_and_remote_tags_are_independent() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let base = repo.commit("base");
        repo.git(&["remote", "add", "origin", repo.path()]);
        repo.git(&["checkout", "-b", "temporary"]);
        repo.write("a", "remote");
        let remote = repo.commit("remote only");
        repo.git(&["update-ref", "refs/remotes/origin/main", &remote]);
        repo.git(&["update-ref", "refs/gitgt/remote-tags/origin/v1", &remote]);
        repo.write("a", "unrelated");
        let unrelated = repo.commit("unrelated remote");
        repo.git(&["update-ref", "refs/remotes/origin/other", &unrelated]);
        repo.git(&["checkout", "main"]);
        repo.git(&["branch", "-D", "temporary"]);
        repo.git(&["branch", "--set-upstream-to=origin/main", "main"]);
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let mut request = query("all");
        request.remote = true;
        request.related_remotes = true;
        request.remote_tags = Some(false);
        let result = read_graph_page(repo.path(), request, &job).unwrap();
        assert!(result.commits.iter().any(|c| c.sha == remote));
        assert!(!result.commits.iter().any(|c| c.sha == unrelated));
        assert!(result.refs.iter().any(|r| r.name == "origin/main"));
        assert!(!result.refs.iter().any(|r| r.name == "origin/other"));
        let mut request = query("all");
        request.remote = false;
        request.remote_tags = Some(true);
        let result = read_graph_page(repo.path(), request, &job).unwrap();
        assert!(result.commits.iter().any(|c| c.sha == remote));
        assert!(result.commits.iter().any(|c| c.sha == base));
        assert!(result.refs.iter().any(|r| r.kind == "remote-tag"));
        assert!(!result.refs.iter().any(|r| r.kind == "remote"));
    }

    #[test]
    fn related_remote_scope_skips_missing_upstream_refs() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let head = repo.commit("base");
        repo.git(&["remote", "add", "origin", repo.path()]);
        repo.git(&["update-ref", "refs/remotes/origin/main", &head]);
        repo.git(&["branch", "--set-upstream-to=origin/main", "main"]);
        repo.git(&["branch", "stale"]);
        repo.git(&["config", "branch.stale.remote", "origin"]);
        repo.git(&["config", "branch.stale.merge", "refs/heads/deleted"]);

        let mut request = query("all");
        request.remote = true;
        request.related_remotes = true;
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });
        let snapshot = read_refs(repo.path(), &request, &job.cancel, None).unwrap();
        assert_eq!(snapshot.related, vec!["refs/remotes/origin/main"]);

        let page = read_graph_page(repo.path(), request.clone(), &job).unwrap();
        assert_eq!(page.head, head);
        assert!(page.commits.iter().any(|commit| commit.sha == head));

        let located = locate_graph_page(repo.path(), request, &head, &job)
            .unwrap()
            .unwrap();
        assert_eq!(located.head, head);
        assert!(located.commits.iter().any(|commit| commit.sha == head));
    }

    #[test]
    fn commit_labels_include_head_all_ref_kinds_and_current_branch_priority() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "baseline");
        let sha = repo.commit("baseline");
        repo.git(&["branch", "aaa", &sha]);
        repo.git(&["update-ref", "refs/remotes/origin/main", &sha]);
        repo.git(&[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ]);
        repo.git(&["tag", "v1", &sha]);
        repo.git(&["tag", "-a", "v2", "-m", "annotated", &sha]);
        repo.git(&["update-ref", "refs/gitgt/remote-tags/origin/v3", &sha]);

        let cancel = AtomicBool::new(false);
        let (labels, truncated) = graph_labels(repo.path(), &sha, &cancel).unwrap();
        assert!(!truncated);
        assert_eq!(
            labels
                .iter()
                .map(|label| format!("{}:{}", label.kind, label.name))
                .collect::<Vec<_>>(),
            [
                "head:HEAD",
                "local:main",
                "local:aaa",
                "remote:origin/HEAD",
                "remote:origin/main",
                "tag:v1",
                "tag:v2",
                "remote-tag:origin/v3",
            ]
        );
    }

    #[test]
    fn graph_pages_keep_head_or_selected_branch_tip_as_layout_baseline() {
        let repo = super::super::git_test_repo::TestRepo::new();
        repo.write("a", "base");
        let branch_tip = repo.commit("branch tip");
        repo.git(&["branch", "topic"]);
        repo.write("a", "main tip");
        let head = repo.commit("main tip");
        let job = Arc::new(GitReadJob {
            owner: "test".into(),
            root: repo.path().into(),
            cancel: AtomicBool::new(false),
        });

        let page = read_graph_page(repo.path(), query("local"), &job).unwrap();
        assert_eq!(page.baseline.as_deref(), Some(head.as_str()));

        let mut branch_query = query("branch");
        branch_query.branch = Some("topic".into());
        let page = read_graph_page(repo.path(), branch_query, &job).unwrap();
        assert_eq!(page.baseline.as_deref(), Some(branch_tip.as_str()));

        let mut branch_query = query("branch");
        branch_query.branch = Some("topic".into());
        let located = locate_graph_page(repo.path(), branch_query, &branch_tip, &job)
            .unwrap()
            .unwrap();
        assert_eq!(located.baseline.as_deref(), Some(branch_tip.as_str()));
    }
}
