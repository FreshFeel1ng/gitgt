import { resolve } from 'node:path'

/** Builds and cleanup must agree even on case-insensitive filesystems. */
export function developmentIdentity({ name, identifier, development }) {
  if (
    typeof name !== 'string' ||
    typeof identifier !== 'string' ||
    typeof development?.name !== 'string' ||
    !/^[A-Za-z][A-Za-z0-9 -]{0,47}$/.test(development.name) ||
    development.name.trim() !== development.name ||
    development.name.toLowerCase() === name.trim().toLowerCase() ||
    !/^[a-z][a-z0-9]*(\.[a-z][a-z0-9]*){2,}$/.test(development.identifier) ||
    development.identifier === identifier.trim().toLowerCase()
  )
    throw new Error('development: use a distinct valid name and identifier')
  return development
}

/** Derive a development overlay without rewriting production product/native metadata. */
export function buildProfile(
  config,
  tauri,
  input,
  environment = process.env,
  root = process.cwd(),
) {
  const development = input[0] === 'dev' || input.includes('--development')
  const args = input.filter((argument) => argument !== '--development' && argument !== '--')
  const developmentTarget = resolve(root, 'src-tauri/target/development')
  if (!development) {
    const production = { ...environment, VITE_GITGT_DEVELOPMENT: 'false' }
    if (
      production.CARGO_TARGET_DIR &&
      resolve(root, production.CARGO_TARGET_DIR) === developmentTarget
    )
      delete production.CARGO_TARGET_DIR
    return { args, environment: production }
  }
  if (args.some((argument) => /^(?:--config(?:=|$)|-c)/.test(argument)))
    throw new Error('Development identity cannot be overridden with --config')
  const { name, identifier } = developmentIdentity(config)
  const overlay = {
    productName: name,
    identifier,
    // The Windows installer also identifies running applications by executable name.
    ...(args[0] === 'build' && tauri.bundle?.targets?.includes('nsis')
      ? { mainBinaryName: name }
      : {}),
    app: {
      windows: tauri.app.windows.map((window) => ({ ...window, title: name })),
    },
    bundle: { createUpdaterArtifacts: false },
  }
  return {
    args: [...args, '--config', JSON.stringify(overlay)],
    environment: {
      ...environment,
      VITE_GITGT_DEVELOPMENT: 'true',
      CARGO_TARGET_DIR: developmentTarget,
    },
  }
}
