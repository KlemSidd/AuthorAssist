/**
 * Android has no folder picker in the dialog plugin, so a choice that needs
 * one is not offered there.
 */
export function canPickFolder(agent: string = navigator.userAgent): boolean {
  return !/android/i.test(agent);
}
