/** Book `.nwd` vs companion Compendium `.nwd` load/save (issue #28). */
import {
  compendiumList,
  compendiumRead,
  compendiumWriteText,
  nwdRead,
  nwdWrite,
  type WriteAck,
} from "../ipc";

export function isCompendiumRel(rel: string): boolean {
  return rel.replace(/\\/g, "/").startsWith("compendium/");
}

export async function readDoc(rel: string): Promise<{ text: string; hash: string }> {
  if (isCompendiumRel(rel)) {
    const list = await compendiumList();
    const meta = list.find((e) => e.nwd === rel);
    if (!meta) {
      throw { code: "not-found", message: `No Compendium sheet at ${rel}` };
    }
    const r = await compendiumRead(meta.id);
    return { text: r.nwd, hash: r.hash };
  }
  const d = await nwdRead(rel);
  return { text: d.text, hash: d.hash };
}

export async function writeDoc(
  rel: string,
  text: string,
  expectedHash: string,
  clearLock = false,
): Promise<WriteAck> {
  if (isCompendiumRel(rel)) {
    const list = await compendiumList();
    const meta = list.find((e) => e.nwd === rel);
    if (!meta) {
      throw { code: "not-found", message: `No Compendium sheet at ${rel}` };
    }
    return compendiumWriteText(meta.id, text, expectedHash);
  }
  return nwdWrite(rel, text, expectedHash, clearLock);
}
