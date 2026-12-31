/** A span the writer asked to rewrite, in CodeMirror positions (design § Selection rewrite). */
export type RewriteTarget = {
  path: string;
  from: number;
  to: number;
  text: string;
  before: string;
  after: string;
};
