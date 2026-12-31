/** Last-opened stamp in the writer's locale. An empty or unreadable stamp stays blank. */
export function formatOpened(
  iso: string,
  locales?: Intl.LocalesArgument,
  timeZone?: string,
): string {
  if (!iso.trim()) {
    return "";
  }
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    return "";
  }
  return new Intl.DateTimeFormat(locales, { dateStyle: "medium", timeZone }).format(date);
}
