/** WebKit can report the final IME key as 229 after composition has ended. */
export function isCompositionKey(event: KeyboardEvent): boolean {
  return event.isComposing || event.keyCode === 229
}
