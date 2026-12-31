/**
 * Debian changelog entries: "  * " then the text, wrapped at 80 columns with
 * continuation lines indented four spaces (lintian
 * debian-changelog-line-too-long). A single word longer than the line is kept
 * whole rather than split.
 */
export const CHANGELOG_WIDTH = 80;

export function changelogItem(text, width = CHANGELOG_WIDTH) {
  const words = String(text).trim().split(/\s+/).filter(Boolean);
  const lines = [];
  let line = "  *";
  let hasWord = false;
  for (const word of words) {
    if (hasWord && line.length + 1 + word.length > width) {
      lines.push(line);
      line = "   "; // four spaces once the next word's leading space is added
      hasWord = false;
    }
    line += ` ${word}`;
    hasWord = true;
  }
  lines.push(line);
  return lines.join("\n");
}
