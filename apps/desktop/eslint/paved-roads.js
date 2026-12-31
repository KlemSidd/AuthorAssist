/**
 * Paved-road bans. The messages name the fix so the next change does not
 * invent a new effect, timer, or raw markup path, or hand-roll a control
 * that @ui-sdk/svelte already ships.
 */

const timing =
  "Derive the value, handle the event, or call afterDelay in windowClose.ts, the module that owns timing.";
const outside =
  "Derive the value, handle the event, or call syncOutside, the helper that syncs with an outside system.";

const TIMERS = new Set(["setTimeout", "requestAnimationFrame", "requestIdleCallback"]);

function calleeName(node) {
  if (node.type === "Identifier") {
    return node.name;
  }
  if (
    node.type === "MemberExpression" &&
    node.computed === false &&
    node.property.type === "Identifier"
  ) {
    return node.property.name;
  }
  return null;
}

/** Native form controls and their @ui-sdk/svelte replacements. */
const ELEMENTS = {
  button: "@ui-sdk/svelte/button (or toggle, or a menu, popover, or dialog trigger)",
  select: "@ui-sdk/svelte/select, combobox, or listbox",
  textarea: "@ui-sdk/svelte/textarea",
  dialog: "@ui-sdk/svelte/dialog, alert-dialog, or drawer",
  details: "@ui-sdk/svelte/collapsible or accordion",
  progress: "@ui-sdk/svelte/progress",
  meter: "@ui-sdk/svelte/meter",
};

/** `<input type=…>` and its replacement. Any other type is a text input. */
const INPUT_TYPES = {
  checkbox: "@ui-sdk/svelte/checkbox or switch",
  radio: "@ui-sdk/svelte/radio",
  file: "@ui-sdk/svelte/file-input",
  number: "@ui-sdk/svelte/number-input",
  password: "@ui-sdk/svelte/password-input",
  range: "@ui-sdk/svelte/slider",
  date: "@ui-sdk/svelte/date-input or date-picker",
  time: "@ui-sdk/svelte/time-input",
  color: "@ui-sdk/svelte/color-picker",
};
const INPUT = "@ui-sdk/svelte/input (inside field for a label)";

/** ARIA widget roles. A hand-rolled widget skips the SDK's keyboard and focus model. */
const ROLES = {
  button: ELEMENTS.button,
  checkbox: INPUT_TYPES.checkbox,
  switch: "@ui-sdk/svelte/switch",
  radio: INPUT_TYPES.radio,
  radiogroup: INPUT_TYPES.radio,
  slider: INPUT_TYPES.range,
  spinbutton: INPUT_TYPES.number,
  textbox: INPUT,
  searchbox: INPUT,
  combobox: "@ui-sdk/svelte/combobox or autocomplete",
  listbox: "@ui-sdk/svelte/listbox",
  option: "@ui-sdk/svelte/listbox, select, or combobox",
  menu: "@ui-sdk/svelte/menu",
  menubar: "@ui-sdk/svelte/menubar",
  menuitem: "@ui-sdk/svelte/menu",
  menuitemcheckbox: "@ui-sdk/svelte/menu",
  menuitemradio: "@ui-sdk/svelte/menu",
  dialog: ELEMENTS.dialog,
  alertdialog: "@ui-sdk/svelte/alert-dialog",
  tab: "@ui-sdk/svelte/tabs",
  tablist: "@ui-sdk/svelte/tabs",
  tabpanel: "@ui-sdk/svelte/tabs",
  toolbar: "@ui-sdk/svelte/toolbar",
  tooltip: "@ui-sdk/svelte/tooltip",
  tree: "@ui-sdk/svelte/tree",
  treeitem: "@ui-sdk/svelte/tree",
  progressbar: ELEMENTS.progress,
  meter: ELEMENTS.meter,
};

/** The static value of an attribute, or null when it is absent or dynamic. */
function staticAttr(node, name) {
  for (const attr of node.startTag.attributes) {
    if (attr.type !== "SvelteAttribute" || attr.key.name !== name) {
      continue;
    }
    if (attr.value.length === 1 && attr.value[0].type === "SvelteLiteral") {
      return attr.value[0].value;
    }
    return attr.value.length === 0 ? "" : null;
  }
  return null;
}

function hasAttr(node, name) {
  return node.startTag.attributes.some(
    (attr) => attr.type === "SvelteAttribute" && attr.key.name === name,
  );
}

/**
 * The element an SDK part renders through its `render` snippet: the
 * snippet's own child, spreading the props the part hands it. The SDK owns
 * its behavior, so it is not a raw control.
 */
function isSdkRenderTarget(node) {
  const parent = node.parent;
  return (
    parent?.type === "SvelteSnippetBlock" &&
    parent.id.name === "render" &&
    node.startTag.attributes.some((attr) => attr.type === "SvelteSpreadAttribute")
  );
}

/** What a raw control in markup should be instead, or null when it is not one. */
function rawControl(node) {
  if (isSdkRenderTarget(node)) {
    return null;
  }
  let tag = null;
  if (node.kind === "html") {
    tag = node.name.name;
  } else if (node.kind === "special" && node.name.name === "svelte:element") {
    tag = staticAttr(node, "this");
  }
  if (tag === null) {
    return null;
  }
  if (tag === "input") {
    const type = (staticAttr(node, "type") ?? "text").toLowerCase();
    if (type === "hidden") {
      return null;
    }
    return { what: `<input type="${type}">`, use: INPUT_TYPES[type] ?? INPUT };
  }
  if (Object.hasOwn(ELEMENTS, tag)) {
    return { what: `<${tag}>`, use: ELEMENTS[tag] };
  }
  const role = staticAttr(node, "role");
  if (role !== null && Object.hasOwn(ROLES, role)) {
    return { what: `role="${role}"`, use: ROLES[role] };
  }
  if (hasAttr(node, "contenteditable")) {
    return { what: "contenteditable", use: "a CodeMirror view or @ui-sdk/svelte/textarea" };
  }
  return null;
}

function callsEffect(node) {
  const callee = node.callee;
  if (callee.type === "Identifier") {
    return callee.name === "$effect";
  }
  return (
    callee.type === "MemberExpression" &&
    callee.object.type === "Identifier" &&
    callee.object.name === "$effect"
  );
}

const plugin = {
  meta: { name: "paved-roads" },
  rules: {
    "no-effect": {
      meta: {
        type: "problem",
        docs: { description: "Ban a direct $effect outside the allowlist." },
        schema: [],
        messages: { effect: outside },
      },
      create(context) {
        return {
          CallExpression(node) {
            if (callsEffect(node)) {
              context.report({ node, messageId: "effect" });
            }
          },
        };
      },
    },
    "no-timer": {
      meta: {
        type: "problem",
        docs: { description: "Ban a timer outside the allowlist." },
        schema: [],
        messages: { timer: timing },
      },
      create(context) {
        return {
          CallExpression(node) {
            const name = calleeName(node.callee);
            if (name !== null && TIMERS.has(name)) {
              context.report({ node, messageId: "timer" });
            }
          },
        };
      },
    },
    "no-raw-html": {
      meta: {
        type: "problem",
        docs: { description: "Ban {@html}." },
        schema: [],
        messages: { raw: "The webview does not render raw markup." },
      },
      create(context) {
        return {
          "SvelteMustacheTag[kind=raw]"(node) {
            context.report({ node, messageId: "raw" });
          },
        };
      },
    },
    "ui-sdk-controls": {
      meta: {
        type: "problem",
        docs: { description: "Build controls from @ui-sdk/svelte. There is no allowlist." },
        schema: [],
        messages: { control: "Raw {{what}}. Use {{use}}." },
      },
      create(context) {
        return {
          SvelteElement(node) {
            const control = rawControl(node);
            if (control !== null) {
              context.report({ node: node.startTag, messageId: "control", data: control });
            }
          },
        };
      },
    },
  },
};

export default plugin;
