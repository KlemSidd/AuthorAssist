/**
 * In-browser Tauri IPC mock for Playwright.
 * Must stay plain JS: Playwright serializes this function into the page.
 */
export function installMockTauri() {
  function hash(text) {
    let h = 2166136261;
    for (let i = 0; i < text.length; i++) {
      h ^= text.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return (h >>> 0).toString(16).padStart(8, "0");
  }

  function slugify(name) {
    const s = String(name)
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "");
    return s || "item";
  }

  const sceneRel = "books/the-wake/content/ccccccccccccc.nwd";
  const sceneText = "# Harbor night\n\nThe tide pulled at the pilings.\n";
  /** Commands the UI called that this mock does not handle (see e2e/fixtures.ts). */
  window.__aaUnhandled = [];
  const files = {
    [sceneRel]: { text: sceneText, hash: hash(sceneText) },
  };

  function rememberFile(handle, text) {
    const rel = `books/the-wake/content/${handle}.nwd`;
    files[rel] = { text, hash: hash(text) };
    return rel;
  }

  // Attribution span maps by path (scalar offsets). Harbor night starts with
  // the template heading, accepted Check text, then the writer's own words.
  const attributionSpans = {
    [sceneRel]: [
      { start: 0, end: 16, source: "boilerplate", checkedAgainstCompendium: false },
      { start: 16, end: 31, source: "tooling-llm", job: "check", patchId: "pat_e2e", checkedAgainstCompendium: true },
      { start: 31, end: 48, source: "user", checkedAgainstCompendium: false },
    ],
  };

  function files_text(path) {
    return files[path]?.text ?? "";
  }

  /** One classified change, like crates/attribution spans::apply_change (no coalesce). */
  function spliceSpans(spans, ch) {
    const from = Number(ch.from);
    const to = Number(ch.to);
    const ins = Number(ch.insertLen ?? 0);
    const delta = ins - (to - from);
    const out = [];
    for (const sp of spans) {
      if (sp.end <= from) {
        out.push(sp);
        continue;
      }
      if (sp.start >= to) {
        out.push({ ...sp, start: sp.start + delta, end: sp.end + delta });
        continue;
      }
      if (sp.start < from) out.push({ ...sp, end: from });
      if (sp.end > to) out.push({ ...sp, start: from + ins, end: sp.end + delta });
    }
    if (ins > 0) {
      out.push({ start: from, end: from + ins, source: ch.source ?? "user", checkedAgainstCompendium: false });
    }
    return out.sort((a, b) => a.start - b.start);
  }

  const mcpConnections = [];
  // What `offered` in crates/aa-ipc/src/grants.rs says. A test in crates/aa-engine/src/agent.rs
  // checks both lines.
  const agentOffered = {
    panel: {"Compendium":["read","propose","act"],"Editing":["read"],"Library":["read"],"Planning":["off","read","propose","act"]},
    mcp: {"Attribution":["off","read","act"],"Compendium":["off","read","propose","act"],"Diagnostics":["off","read"],"Editing":["off","read","propose","act"],"Export":["off","read","act"],"Import":["off","read","act"],"Inbox":["off","read","act"],"Jobs":["off","read","propose","act"],"Library":["off","read","propose"],"Metadata":["off","read","act"],"Planning":["off","read","propose","act"],"Publishing":["off","read","act"],"Remotes":["off","read","act"]},
  };
  const agentAreas = [
    "Library",
    "Editing",
    "Compendium",
    "Inbox",
    "Jobs",
    "Metadata",
    "Publishing",
    "Export",
    "Import",
    "Remotes",
    "Planning",
    "Attribution",
    "Diagnostics",
  ];
  const agentDefault = (surface, area) =>
    surface === "panel" && ["Planning", "Compendium"].includes(area) ? "propose" : "read";
  const emptyGrants = () => ({ application: {}, universes: {}, books: {} });
  const closedGrants = (surface) => ({
    ...emptyGrants(),
    application: Object.fromEntries(Object.keys(agentOffered[surface]).map((area) => [area, "off"])),
  });
  // A test sets `__aaGrantsDamaged` (surfaces whose file could not be read) or `__aaGrants`
  // before the page loads.
  let grantsDamaged = window.__aaGrantsDamaged ?? [];
  const agentGrants = Object.fromEntries(
    ["panel", "mcp"].map((surface) => [
      surface,
      grantsDamaged.includes(surface)
        ? closedGrants(surface)
        : { ...emptyGrants(), ...(window.__aaGrants?.[surface] ?? {}) },
    ]),
  );
  const grantsView = () => ({
    areas: agentAreas,
    ...Object.fromEntries(
      ["panel", "mcp"].map((surface) => [
        surface,
        {
          grants: structuredClone(agentGrants[surface]),
          offered: agentOffered[surface],
          universeOnly:
            surface === "mcp" ? ["Attribution", "Compendium", "Diagnostics", "Jobs", "Remotes"] : [],
          defaults: Object.fromEntries(
            Object.keys(agentOffered[surface]).map((area) => [area, agentDefault(surface, area)]),
          ),
          problem: grantsDamaged.includes(surface)
            ? "agent-grants.json: expected value at line 1 column 1"
            : null,
        },
      ]),
    ),
  });
  const agentLevel = (surface, area, bookId) => {
    const store = agentGrants[surface];
    return (
      store.books?.[`${universe.id}/${bookId}`]?.[area] ??
      store.universes?.[universe.id]?.[area] ??
      store.application?.[area] ??
      agentDefault(surface, area)
    );
  };
  let agentActivity = [];
  let mcpClient = false;
  try {
    mcpClient = localStorage.getItem("aa-e2e-mcp-client") === "1";
  } catch (e) {
    mcpClient = false;
  }
  let flags = {
    jobsEnabled: true,
    workshopEnabled: true,
    githubEasyButton: true,
    mcpServer: false,
    mcpClient,
    mcpServerHttp: false,
    mcpHttpPort: 8756,
    storyChatEnabled: true,
  };
  const outsideTools = mcpClient
    ? [
        { id: "mcs_fix/echo", serverLabel: "Ephemeris", tool: "echo" },
        { id: "mcs_fix/slow", serverLabel: "Ephemeris", tool: "slow" },
      ]
    : [];

  const REGISTRY_KEY = "aa-e2e-outside-registry";

  function readRegistry() {
    try {
      const raw = localStorage.getItem(REGISTRY_KEY);
      return raw ? JSON.parse(raw) : [];
    } catch (e) {
      return [];
    }
  }

  function writeRegistry(servers) {
    localStorage.setItem(REGISTRY_KEY, JSON.stringify(servers));
  }

  function publicServer(server) {
    return {
      id: server.id,
      label: server.label,
      command: server.command,
      args: server.args || [],
      envNames: server.envNames || [],
      enabled: server.enabled !== false,
      jobs: server.jobs || ["workshop"],
      timeoutSecs: server.timeoutSecs || 60,
      approval: server.approval === "each-call" ? "each-call" : "per-job",
      tools: server.tools || [],
    };
  }

  function previewOf(draft) {
    const env = draft.env || {};
    return {
      command: draft.command,
      args: draft.args || [],
      envNames: Object.keys(env).sort(),
      confirmed: false,
    };
  }

  function assertConsent(draft, consent) {
    const preview = previewOf(draft);
    if (!consent || !consent.confirmed) {
      throw { code: "mcp-client", message: "confirmation is required before saving an outside MCP server" };
    }
    if (
      consent.command !== preview.command ||
      JSON.stringify(consent.args || []) !== JSON.stringify(preview.args) ||
      JSON.stringify(consent.envNames || []) !== JSON.stringify(preview.envNames)
    ) {
      throw { code: "mcp-client", message: "confirmation does not match the command, arguments, or env names" };
    }
    return preview;
  }

  const extraBooks = Array.isArray(window.__aaExtraBooks) ? window.__aaExtraBooks : [];

  const universe = {
    schemaVersion: 1,
    id: "u1",
    name: "Ember Sea",
    books: [
      {
        id: "the-wake",
        slug: "the-wake",
        title: "The Wake",
        order: 1,
        path: "books/the-wake",
      },
      ...extraBooks,
    ],
    ...(Array.isArray(window.__aaSeries) ? { series: window.__aaSeries } : {}),
  };

  /** Universe renames and deletes this page load, applied to the Library. */
  const renamedUniverses = new Map();
  const deletedUniverses = new Set();
  const universeNames = { u1: "Ember Sea", u2: "Lantern Market", u3: "Glass River" };

  /** Book ids removed this page load, kept off the Library shelf. */
  const removedBooks = new Set();

  const blurbs = {
    aaaaaaaaaaaaa: "A harbor book",
    bbbbbbbbbbbbb: "The first night",
    ccccccccccccc: "Tide against the pilings",
    "5555555555555": "Under the pier",
    "1111111111111": "Lamps along the market",
    "4444444444444": "The gate at dawn",
  };

  const tree = [
    {
      handle: "0000000000001",
      parent: null,
      order: 0,
      itemType: "ROOT",
      class: "NOVEL",
      name: "Novel",
      rel: null,
      heading: null,
    },
    {
      handle: "aaaaaaaaaaaaa",
      parent: "0000000000001",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Title Page",
      rel: rememberFile("aaaaaaaaaaaaa", "# Title Page\n\n%Synopsis: A harbor book\n"),
      heading: "H1",
    },
    {
      handle: "bbbbbbbbbbbbb",
      parent: "0000000000001",
      order: 1,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Chapter 1",
      rel: rememberFile("bbbbbbbbbbbbb", "## Chapter 1\n\n%Synopsis: The first night\n"),
      heading: "H2",
    },
    {
      handle: "ccccccccccccc",
      parent: "bbbbbbbbbbbbb",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Harbor night",
      rel: sceneRel,
      heading: "H3",
    },
    {
      handle: "5555555555555",
      parent: "bbbbbbbbbbbbb",
      order: 1,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Pilings",
      rel: rememberFile("5555555555555", "### Pilings\n\n%Short: Under the pier\n"),
      heading: "H3",
    },
    {
      handle: "ddddddddddddd",
      parent: "0000000000001",
      order: 2,
      itemType: "FOLDER",
      class: "NOVEL",
      name: "Act One",
      rel: null,
      heading: null,
    },
    {
      handle: "eeeeeeeeeeeee",
      parent: "ddddddddddddd",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Quay",
      rel: rememberFile("eeeeeeeeeeeee", "## Quay\n\n"),
      heading: "H2",
    },
    {
      handle: "fffffffffffff",
      parent: "ddddddddddddd",
      order: 1,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Market",
      rel: rememberFile("fffffffffffff", "## Market\n\n"),
      heading: "H2",
    },
    {
      handle: "1111111111111",
      parent: "fffffffffffff",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Lanterns",
      rel: rememberFile("1111111111111", "### Lanterns\n\n%Short: Lamps along the market\n"),
      heading: "H3",
    },
    {
      handle: "2222222222222",
      parent: "0000000000001",
      order: 3,
      itemType: "FOLDER",
      class: "NOVEL",
      name: "Act Two",
      rel: null,
      heading: null,
    },
    {
      handle: "3333333333333",
      parent: "2222222222222",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Gate",
      rel: rememberFile("3333333333333", "## Gate\n\n"),
      heading: "H2",
    },
    {
      handle: "4444444444444",
      parent: "3333333333333",
      order: 0,
      itemType: "FILE",
      class: "NOVEL",
      layout: "DOCUMENT",
      name: "Low tide",
      rel: rememberFile("4444444444444", "### Low tide\n\n%Short: The gate at dawn\n"),
      heading: "H3",
    },
  ];

  // Saved nwx word counts (FileFormatSpec 1.5 rules) for the outline totals.
  const savedWords = {
    aaaaaaaaaaaaa: 2,
    bbbbbbbbbbbbb: 2,
    ccccccccccccc: 8,
    "5555555555555": 1,
    eeeeeeeeeeeee: 1,
    fffffffffffff: 1,
    "1111111111111": 1,
    "3333333333333": 1,
    "4444444444444": 2,
  };
  for (const item of tree) {
    if (item.handle in savedWords) {
      item.wordCount = savedWords[item.handle];
    }
  }

  const bookTrees = { "the-wake": tree };

  // Snowflake plan (docs/snowflake-design.md). Mirrors universe::plan for the
  // novel sizing: notes under a Plan folder in the PLOT root, derived Review.
  const PLAN_STEPS = [
    { id: "sentence", number: 1, label: "One sentence", note: true, up: [], hours: 1 },
    { id: "paragraph", number: 2, label: "One paragraph", note: true, up: ["sentence"], hours: 1 },
    { id: "characters", number: 3, label: "Characters", note: false, up: ["paragraph"], hours: 1 },
    { id: "page", number: 4, label: "One-page synopsis", note: true, up: ["paragraph", "characters"], hours: 4 },
    { id: "character-synopses", number: 5, label: "Character synopses", note: false, up: ["characters", "page"], hours: 12 },
    { id: "four-pages", number: 6, label: "Four-page synopsis", note: true, up: ["page", "character-synopses"], hours: 40 },
    { id: "charts", number: 7, label: "Character charts", note: false, up: ["characters", "character-synopses"], hours: 40 },
    { id: "scenes", number: 8, label: "Scene list", note: true, up: ["four-pages"], hours: 40 },
    { id: "narratives", number: 9, label: "Scene narratives", note: true, up: ["scenes"], hours: 40, optional: true },
    { id: "draft", number: 10, label: "Build outline & draft", note: false, up: ["scenes"], hours: null },
  ];
  const PLAN_TARGETS = {
    "sentence.words.max": 15,
    "paragraph.sentences.min": 4,
    "paragraph.sentences.max": 6,
    "paragraph.disasters.min": 3,
    "paragraph.disasters.max": 3,
    "page.words.min": 300,
    "page.words.max": 900,
    "four-pages.words.min": 1500,
    "four-pages.words.max": 3000,
    "scenes.rows.min": 50,
    "scenes.rows.max": 150,
  };
  const plans = new Map();

  function mockSceneRows(text) {
    const rows = [];
    let chapter = null;
    let row = null;
    for (const raw of text.split("\n")) {
      const line = raw.trim();
      const h = line.match(/^(#{1,4}) (.*)$/);
      if (h) {
        if (h[1].length === 2) {
          chapter = h[2].trim();
          row = null;
        } else if (h[1].length === 3) {
          row = { rowId: null, chapter, title: h[2].trim(), pov: null, synopsis: null, plan: {}, notes: [] };
          rows.push(row);
        } else row = null;
        continue;
      }
      if (!row) continue;
      let m;
      if ((m = line.match(/^@pov:\s*(.*)$/i))) row.pov = m[1].trim() || null;
      else if ((m = line.match(/^%\s*synopsis:\s*(.*)$/i))) row.synopsis = m[1].trim() || null;
      else if ((m = line.match(/^%\s*Plan\.([\w-]+):\s*(.*)$/i))) {
        if (m[1].toLowerCase() === "row") row.rowId = m[2].trim();
        else row.plan[m[1].toLowerCase()] = m[2].trim();
      } else if (line) row.notes.push(line);
    }
    return rows;
  }

  function mockRenderRows(rows) {
    let out = "# Scene list\n\n";
    const chapters = [];
    for (const r of rows) if (!chapters.includes(r.chapter)) chapters.push(r.chapter);
    chapters.sort((a, b) => (a === null) - (b === null) || 0).sort((a, b) => (a === null ? -1 : b === null ? 1 : 0));
    for (const ch of chapters) {
      if (ch) out += `## ${ch}\n\n`;
      for (const r of rows.filter((x) => x.chapter === ch)) {
        out += `### ${r.title}\n`;
        if (r.pov) out += `@pov: ${r.pov}\n`;
        if (r.synopsis) out += `%Synopsis: ${r.synopsis}\n`;
        for (const [k, v] of Object.entries(r.plan)) out += `%Plan.${k}: ${v}\n`;
        if (r.rowId) out += `%Plan.row: ${r.rowId}\n`;
        out += "\n";
      }
    }
    return out.trimEnd() + "\n";
  }

  function sceneNote(bookId) {
    const plan = plans.get(bookId);
    const handle = plan?.notes.scenes;
    return handle ? `books/${bookId}/content/${handle}.nwd` : null;
  }
  let rowSeq = 0;

  function mockImportOutline(bookId) {
    const plan = plans.get(bookId);
    plan.built = plan.built ?? {};
    const items = bookTrees[bookId] ?? [];
    const rel = sceneNote(bookId);
    const rows = mockSceneRows(files[rel].text);
    const linked = new Set(Object.values(plan.built));
    let added = 0;
    for (const item of items) {
      if (item.class !== "NOVEL" || item.heading !== "H3" || linked.has(item.handle)) continue;
      const parent = items.find((p) => p.handle === item.parent);
      const rowId = `r${rowSeq++}`;
      rows.push({ rowId, chapter: parent?.heading === "H2" ? parent.name : null, title: item.name, pov: null, synopsis: null, plan: {}, notes: [] });
      plan.built[rowId] = item.handle;
      added++;
    }
    const text = mockRenderRows(rows);
    files[rel] = { text, hash: hash(text) };
    return added;
  }
  let planSeq = 0;

  function planHash(plan, id) {
    const handle = plan.notes[id];
    if (!handle) return null;
    const file = files[`books/${plan.bookId}/content/${handle}.nwd`];
    return file ? file.hash : null;
  }

  const MOCK_PACKS = {
    snowflake: {
      id: "snowflake",
      version: 1,
      label: "Snowflake",
      columns: [],
      fieldKey: "snowflake",
      fields: [
        { key: "role", label: "Role", long: false, hint: "hero, villain, mentor…", counts: false, choices: [] },
        { key: "storySentence", label: "Storyline in one sentence", long: true, hint: "", counts: true, choices: [] },
        { key: "motivation", label: "Motivation (abstract)", long: false, hint: "What they want in the large", counts: true, choices: [] },
        { key: "goal", label: "Goal (concrete)", long: false, hint: "What they want this time", counts: true, choices: [] },
        { key: "conflict", label: "Conflict", long: false, hint: "What stops them", counts: true, choices: [] },
        { key: "epiphany", label: "Epiphany", long: true, hint: "What they learn. Leave empty if they don't change.", counts: false, choices: [] },
      ],
    },
    custom: { id: "custom", version: 1, label: "Your own method", columns: [], fieldKey: "plan", fields: [] },
  };

  const packVersions = {};
  const REVISION_STEPS = [
    { id: "scenes", number: 1, label: "Scene map", note: true, hours: null },
    { id: "passes", number: 2, label: "Revision passes", note: true, hours: null, optional: true },
  ];
  MOCK_PACKS.revision = {
    id: "revision",
    version: 1,
    label: "Revision",
    columns: [
      { key: "mark", label: "Mark", choices: ["keep", "cut", "move", "unsure"] },
      { key: "changes", label: "What changes", choices: [] },
    ],
    fieldKey: "revision",
    fields: [],
  };
  const MISBELIEF_STEPS = [
    { id: "characters", number: 1, label: "Belief sheet", note: false, hours: null },
    { id: "origin", number: 2, label: "Where it came from", note: true, hours: null },
    { id: "scenes", number: 3, label: "Scene list", note: true, hours: null },
  ];
  MOCK_PACKS.misbelief = {
    id: "misbelief",
    version: 1,
    label: "Misbelief",
    columns: [{ key: "pressure", label: "What it does to the belief", choices: [] }],
    fieldKey: "misbelief",
    fields: [
      { key: "belief", label: "The false belief", long: true, hint: "", counts: true, choices: [] },
      { key: "want", label: "What they want", long: false, hint: "", counts: true, choices: [] },
      { key: "cost", label: "What the belief costs them", long: false, hint: "", counts: true, choices: [] },
      {
        key: "arc",
        label: "Arc",
        long: false,
        hint: "",
        counts: false,
        choices: ["changes", "hardens", "already knows the truth", "no false belief"],
      },
    ],
  };
  const DISCOVERY_STEPS = [
    { id: "log", number: 1, label: "Discovery log", note: true, hours: null },
    { id: "scenes", number: 2, label: "Tentpoles", note: true, hours: null, optional: true },
  ];
  MOCK_PACKS.discovery = { id: "discovery", version: 1, label: "Discovery", columns: [], fieldKey: "discovery", fields: [] };
  const SHAPE_STEPS = [{ id: "scenes", number: 1, label: "Turn list", note: true, hours: null }];
  MOCK_PACKS.shape = { id: "shape", version: 1, label: "Shape", columns: [], fieldKey: "shape", fields: [] };
  const MOCK_SHAPES = [
    { id: "three-act", label: "Three acts", help: "A short opening, a long middle, a short close.", turns: ["Opening", "First turn", "Midpoint", "Second turn", "Ending"] },
    { id: "four-part", label: "Four-part contrast", help: "A third part that makes the reader see the first two differently.", turns: ["Introduce", "Develop", "Recontextualize", "Settle"] },
  ];
  const packWithShape = (pack, shape) => {
    const preset = MOCK_SHAPES.find((s) => s.id === shape);
    return preset ? { ...pack, columns: [{ key: "turn", label: "Turn", choices: preset.turns }, ...pack.columns] } : pack;
  };
  const stepsOf = (method) =>
    method === "snowflake"
      ? PLAN_STEPS
      : method === "revision"
        ? REVISION_STEPS
        : method === "misbelief"
          ? MISBELIEF_STEPS
          : method === "discovery"
            ? DISCOVERY_STEPS
            : method === "shape"
              ? SHAPE_STEPS
              : [];

  function planStatus(bookId) {
    const plan = plans.get(bookId);
    if (!plan) {
      return { bookId, plan: null, steps: [], done: 0, total: 0, sizing: null, targets: {}, editable: true, pack: MOCK_PACKS.snowflake };
    }
    const method = plan.method ?? "snowflake";
    const defs = [...stepsOf(method), ...plan.custom];
    const ids = [...plan.order.filter((id) => plan.steps[id]), ...defs.map((d) => d.id).filter((id) => !plan.order.includes(id))];
    const steps = ids.map((id) => {
      const def = defs.find((d) => d.id === id);
      const stored = plan.steps[def.id];
      const reviewOf =
        stored.state === "done"
          ? Object.entries(stored.basedOn).filter(([up, h]) => planHash(plan, up) !== h).map(([up]) => up)
          : [];
      const handle = plan.notes[def.id] ?? null;
      return {
        id: def.id,
        number: def.number,
        label: stored.label ?? def.label,
        state: stored.state,
        custom: !!def.custom,
        review: reviewOf.length > 0,
        reviewOf,
        noteRel: handle ? `books/${bookId}/content/${handle}.nwd` : null,
        noteHandle: handle,
        hours: def.hours,
        optional: !!def.optional,
        aim: stored.aim ?? null,
        tests: stored.tests ?? [],
      };
    });
    return {
      bookId,
      plan: { method, steps: plan.steps, targets: {}, ignoredChecks: plan.ignored, order: plan.order, packVersion: 1, shape: plan.shape ?? null },
      pack: packWithShape(MOCK_PACKS[method] ?? MOCK_PACKS.custom, plan.shape),
      shapes: MOCK_SHAPES,
      steps,
      done: steps.filter((s) => s.state === "done").length,
      total: steps.filter((s) => s.state !== "off").length,
      sizing: { form: "novel", basisWords: 90000 },
      targets: PLAN_TARGETS,
      versionOf: (() => {
        const src = universe.books.find((b) => b.id === bookId)?.versionOf;
        const book = src ? universe.books.find((b) => b.id === src) : null;
        return book ? { bookId: book.id, title: book.title } : null;
      })(),
      cast: (plan.steps.characters?.compendiumIds ?? []).map((id) => {
        const entry = sheets[id];
        // Mirrors universe::plan::cast for the plan's pack.
        const pack = MOCK_PACKS[method] ?? MOCK_PACKS.custom;
        const block = entry?.fields?.[pack.fieldKey]?.[bookId] ?? {};
        const counted = pack.fields.filter((f) => f.counts).map((f) => f.key);
        const filled = counted.filter((k) => typeof block[k] === "string" && block[k].trim()).length;
        const byState = method === "misbelief" && ["already knows the truth", "no false belief"].includes(block.arc);
        return {
          id,
          name: entry?.name ?? id,
          missing: !entry,
          fill: byState || (counted.length > 0 && filled === counted.length) ? "complete" : filled > 0 ? "partial" : "empty",
          filled,
        };
      }),
      editable: true,
    };
  }

  const holdings = {
    present: false,
    items: [],
  };
  let holdingSeq = 0xa00;

  function mintHandle() {
    holdingSeq += 1;
    return holdingSeq.toString(16).padStart(13, "0");
  }

  function ensureHoldingsRoot() {
    const existing = holdings.items.find((item) => item.itemType === "ROOT" && item.class === "NOVEL");
    if (existing) {
      holdings.present = true;
      return existing;
    }
    const root = {
      handle: mintHandle(),
      parent: null,
      order: 0,
      itemType: "ROOT",
      class: "NOVEL",
      name: "Holdings",
      rel: null,
      heading: null,
      description: "",
    };
    holdings.items.push(root);
    holdings.present = true;
    return root;
  }

  function subtreeNodes(items, handle) {
    const self = items.find((item) => item.handle === handle);
    if (!self) {
      return [];
    }
    const out = [self];
    const kids = items
      .filter((item) => item.parent === handle)
      .sort((a, b) => a.order - b.order);
    for (const kid of kids) {
      out.push(...subtreeNodes(items, kid.handle));
    }
    return out;
  }

  function boardKids(parent) {
    return tree
      .filter((item) => (item.parent ?? null) === parent)
      .sort((a, b) => a.order - b.order || a.handle.localeCompare(b.handle));
  }

  function boardDoc(item) {
    return item.itemType === "FILE" && item.class === "NOVEL" && item.layout !== "NOTE";
  }

  function boardCard(item, role) {
    return {
      handle: item.handle,
      role,
      name: item.name,
      description: blurbs[item.handle] || "",
      rel: item.rel ?? null,
    };
  }

  function boardScenes(parent) {
    return boardKids(parent)
      .filter((child) => boardDoc(child) && child.heading === "H3")
      .map((child) => boardCard(child, "scene"));
  }

  function boardChapterFile(item) {
    return { card: boardCard(item, "chapter"), scenes: boardScenes(item.handle) };
  }

  function boardChapters(parent) {
    const out = [];
    for (const child of boardKids(parent)) {
      if (child.itemType === "FOLDER" && child.class === "NOVEL") {
        out.push({
          card: {
            handle: child.handle,
            role: "chapter",
            name: child.name,
            description: "",
            rel: null,
          },
          scenes: boardScenes(child.handle),
        });
      } else if (boardDoc(child) && (child.heading === "H2" || child.heading === "H3")) {
        out.push(boardChapterFile(child));
      }
    }
    return out;
  }

  function buildBoard() {
    if (window.__aaBoardOverride) {
      return window.__aaBoardOverride;
    }
    const root = tree.find((item) => item.itemType === "ROOT" && item.class === "NOVEL");
    if (!root) {
      return { novelRoot: "", novelName: "", title: null, bands: [] };
    }
    let title = null;
    const bands = [];
    let run = [];
    function flush() {
      if (run.length) {
        bands.push({ act: null, chapters: run });
        run = [];
      }
    }
    for (const child of boardKids(root.handle)) {
      if (boardDoc(child) && child.heading === "H1" && !title) {
        title = boardCard(child, "title");
        flush();
        bands.push({ act: title, chapters: [] });
        continue;
      }
      if (child.itemType === "FOLDER" && child.class === "NOVEL") {
        flush();
        bands.push({
          act: {
            handle: child.handle,
            role: "act",
            name: child.name,
            description: "",
            rel: null,
          },
          chapters: boardChapters(child.handle),
        });
        continue;
      }
      if (boardDoc(child) && (child.heading === "H2" || child.heading === "H3")) {
        run.push(boardChapterFile(child));
        continue;
      }
      flush();
    }
    flush();
    return {
      novelRoot: root.handle,
      novelName: root.name,
      title,
      bands,
    };
  }

  function defaultNwd(name) {
    const tag = name.split(/\s+/)[0] || name;
    return `# ${name}\n\n@tag: ${tag} | ${name}\n\n%Short: \n\n`;
  }

  function defaultFields(type) {
    if (type === "character") {
      return { description: "", appearance: "", role: "" };
    }
    if (type === "lore") {
      return { summary: "" };
    }
    return { description: "" };
  }

  const lanternText = "# Harbor night\n\nThe tide pulled at the pilings.\nA lantern swung.\n";
  const patches = [
    {
      schemaVersion: 1,
      id: "pat_01",
      createdAt: "2026-09-10T12:00:00Z",
      job: "extract",
      status: "pending",
      kind: "manuscript",
      files: [
        {
          path: sceneRel,
          baseHash: hash(sceneText),
          proposedText: lanternText,
          newFile: false,
          deleteFile: false,
        },
      ],
      summary: "Add lantern",
      author: "agent",
    },
    {
      schemaVersion: 1,
      id: "pat_mcp",
      createdAt: "2026-09-10T12:05:00Z",
      job: "mcp",
      status: "pending",
      kind: "manuscript",
      files: [
        {
          path: sceneRel,
          baseHash: hash(sceneText),
          proposedText: lanternText,
          newFile: false,
          deleteFile: false,
        },
      ],
      summary: "Fix the tide",
      author: "agent",
      origin: {
        kind: "mcp",
        connectionId: "conn_1",
        connectionLabel: "Cursor",
        clientName: "cursor",
        clientVersion: "1.2.3",
      },
    },
  ];
  const inboxMode = localStorage.getItem("aa-e2e-inbox");
  if (inboxMode === "empty") {
    patches.length = 0;
  } else if (inboxMode === "stale") {
    patches.splice(1);
    patches[0].status = "stale";
  }

  const testNwd = defaultNwd("test");
  files["compendium/characters/test.nwd"] = { text: testNwd, hash: hash(testNwd) };

  const sheets = {
    test: {
      schemaVersion: 1,
      id: "test",
      type: "character",
      name: "test",
      slug: "test",
      nwd: "compendium/characters/test.nwd",
      aliases: [],
      tags: ["test"],
      includeInAi: true,
      fields: defaultFields("character"),
      relations: [],
      progressions: [],
    },
  };

  // Two Compendium records: one changes a field, one deletes the page.
  if (inboxMode === "compendium") {
    const json = "compendium/characters/test.json";
    const record = (id, summary, files) => ({
      schemaVersion: 1,
      id,
      createdAt: "2026-09-10T12:00:00Z",
      job: "extract",
      status: "pending",
      kind: "compendium",
      files: files.map((f) => ({ baseHash: "", proposedText: "", newFile: false, deleteFile: false, ...f })),
      summary,
      author: "agent",
    });
    const accepted = { ...sheets.test, fields: { ...sheets.test.fields, role: "navigator" } };
    patches.splice(
      0,
      patches.length,
      record("pat_role", "Set the role of test", [{ path: json, proposedText: JSON.stringify(accepted) }]),
      record("pat_delete", "Delete test", [
        { path: json, deleteFile: true },
        { path: "compendium/characters/test.nwd", deleteFile: true },
      ]),
    );
  }

  /** Apply one Compendium file of a record. False for any other path. */
  function applySheetFile(f) {
    if (!f.path.startsWith("compendium/")) return false;
    const id = f.path.split("/").pop().replace(/\.(json|nwd)$/, "");
    if (f.path.endsWith(".json")) {
      if (f.deleteFile) delete sheets[id];
      else sheets[id] = JSON.parse(f.proposedText);
    } else if (f.deleteFile) {
      delete files[f.path];
    } else {
      files[f.path] = { text: f.proposedText, hash: hash(f.proposedText) };
    }
    return true;
  }

  function metaOf(entry) {
    return {
      id: entry.id,
      type: entry.type,
      name: entry.name,
      slug: entry.slug,
      includeInAi: entry.includeInAi !== false,
      nwd: entry.nwd,
    };
  }

  function readSheet(id) {
    const entry = sheets[id];
    if (!entry) {
      throw { code: "unknown-compendium", message: `unknown ${id}` };
    }
    const file = files[entry.nwd] ?? { text: "", hash: hash("") };
    return { entry: JSON.parse(JSON.stringify(entry)), nwd: file.text, hash: file.hash, entryHash: hash(JSON.stringify(entry)) };
  }

  // Changes from outside this window: an agent, Sync, another window.
  window.__aaSheets = {
    read: (id) => (sheets[id] ? readSheet(id) : null),
    change(id, { fields, text, quiet }) {
      const { nwd } = sheets[id];
      if (fields) sheets[id] = { ...sheets[id], fields: { ...sheets[id].fields, ...fields } };
      if (text !== undefined) files[nwd] = { text, hash: hash(text) };
      if (!quiet) window.__emitTauri("fs:changed", { paths: [nwd.replace(/\.nwd$/, ".json"), nwd] });
    },
    put(sheet) {
      sheets[sheet.entry.id] = sheet.entry;
      files[sheet.entry.nwd] = { text: sheet.nwd, hash: hash(sheet.nwd) };
      window.__emitTauri("doc:replaced", { paths: [sheet.entry.nwd] });
    },
    remove(id) {
      const { nwd } = sheets[id];
      delete sheets[id];
      delete files[nwd];
      window.__emitTauri("doc:replaced", { paths: [nwd.replace(/\.nwd$/, ".json"), nwd] });
    },
    /** An agent's change applied at Act: the page, its Activity row, and the events. */
    act({ id, name, fields, text, summary, surface = "panel", who = "Notes", keeps }) {
      const created = !sheets[id];
      const before = created ? null : readSheet(id);
      if (created) {
        const nwd = `compendium/characters/${id}.nwd`;
        sheets[id] = { ...JSON.parse(JSON.stringify(sheets.test)), id, slug: id, name, nwd };
        files[nwd] = { text: `# ${name}\n`, hash: hash(`# ${name}\n`) };
      }
      const { nwd } = sheets[id];
      if (fields) sheets[id] = { ...sheets[id], fields: { ...sheets[id].fields, ...fields } };
      if (text !== undefined) files[nwd] = { text, hash: hash(text) };
      const n = agentActivity.length + 1;
      agentActivity.push({
        id: `act_${n}`, at: `2026-12-22T09:0${n}:00Z`, universeId: "u1", area: "Compendium", bookId: null,
        pages: [{ id, name: sheets[id].name, created }], surface, who, summary, patchId: `pat_${n}`,
        undone: false, keptNotes: [], keeps, before: { [id]: before }, after: { [id]: JSON.stringify(readSheet(id)) },
      });
      window.__emitTauri("doc:replaced", { paths: [nwd.replace(/\.nwd$/, ".json"), nwd] });
      window.__emitTauri("agent:activity", null);
      return `pat_${n}`;
    },
    /** `hold` keeps the next `compendium_write` from landing until `release()`. */
    hold: false,
    release: null,
    writes: 0,
  };

  // ---- Story chat (design § Story chat). Rust packs and calls the model;
  // this mock packs by bytes and answers with a canned editor reply. ----
  const storySessions = new Map();
  let storySeq = 1;
  // Saved providers (design § In-panel configuration). Keys never reach the mock UI.
  window.__aaProviders = window.__aaProviders ?? [
    { provider: "xai", modelId: "grok-4.7", hasKey: true, isDefault: true, recentModels: [], modelWindows: {}, mcpAvailable: true },
  ];
  function providerWindow(provider, model) {
    const p = window.__aaProviders.find((x) => x.provider === provider) ?? window.__aaProviders[0];
    const override = model === p.modelId ? (p.contextWindow ?? p.modelWindows?.[model] ?? null) : (p.modelWindows?.[model] ?? null);
    const known = /grok/.test(model) ? 256000 : /claude/.test(model) ? 200000 : null;
    const tokens = override ?? known ?? 131072;
    const source = override ? "override" : known ? "known" : "default";
    return {
      provider: p.provider,
      model,
      window: tokens,
      isDefault: source === "default",
      overrideTokens: override,
      source,
    };
  }
  function sessionWindow(s) {
    const def = window.__aaProviders.find((x) => x.isDefault) ?? window.__aaProviders[0];
    return s?.model ? providerWindow(s.model.provider, s.model.modelId) : providerWindow(def.provider, def.modelId);
  }
  window.__aaRewriteAnswer = window.__aaRewriteAnswer ?? ((req) => req.selection.replace(/\bwalk\b/g, "walked").replace(/\bI am\b/g, "I was"));
  window.__aaStoryBudget = window.__aaStoryBudget ?? 6000;
  function storyVisible(text) {
    return text
      .split("\n")
      .filter((l) => !l.trimStart().startsWith("%") || /^%\s*synopsis:/i.test(l.trimStart()))
      .filter((l) => !l.trimStart().startsWith("@"))
      .join("\n")
      .trim();
  }
  function storyWords(text) {
    return text.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
  }
  function storyKey(a) {
    if (a.kind === "book") return `book:${a.bookId}`;
    if (a.kind === "item") return `item:${a.bookId}/${a.handle}`;
    return `compendium:${a.compendiumId}`;
  }
  function storyCatalog(a) {
    const sources = [];
    let label = "";
    let levelLabel = "";
    const addDoc = (item, i) => {
      const text = storyVisible(files[item.rel]?.text ?? "");
      const level = { H1: "title", H2: "unit", H3: "scene", H4: "section" }[item.heading] ?? "scene";
      sources.push({
        path: item.rel,
        kind: "document",
        name: item.name,
        bookId: "the-wake",
        handle: item.handle,
        level,
        levelLabel: { title: "Title page", unit: "Chapter", scene: "Scene", section: "Section" }[level],
        storyIndex: i,
        releaseNumber: null,
        released: true,
        words: storyWords(text),
        bytes: new TextEncoder().encode(text).length,
      });
    };
    if (a.kind === "book") {
      tree.forEach((item, i) => item.rel && item.itemType === "FILE" && addDoc(item, i));
      label = universe.books.find((b) => b.id === a.bookId)?.title ?? a.bookId;
      levelLabel = "Book";
    } else if (a.kind === "item") {
      const inside = new Set([a.handle]);
      tree.forEach((item, i) => {
        if (item.handle === a.handle || (item.parent && inside.has(item.parent))) {
          inside.add(item.handle);
          if (item.rel && item.itemType === "FILE") addDoc(item, i);
        }
      });
      const root = tree.find((t) => t.handle === a.handle);
      label = root?.name ?? a.handle;
      levelLabel = root?.heading === "H2" ? "Chapter" : root?.itemType === "FOLDER" ? "Act" : "Scene";
    } else {
      const entry = sheets[a.compendiumId];
      if (!entry) throw { code: "unknown-compendium", message: a.compendiumId };
      const text = `${entry.name} (${entry.type})\n${storyVisible(files[entry.nwd]?.text ?? "")}`;
      sources.push({
        path: entry.nwd,
        kind: "compendium",
        name: entry.name,
        bookId: null,
        handle: null,
        level: null,
        levelLabel: "Character",
        storyIndex: 0,
        releaseNumber: null,
        released: true,
        words: storyWords(text),
        bytes: new TextEncoder().encode(text).length,
      });
      label = entry.name;
      levelLabel = entry.type[0].toUpperCase() + entry.type.slice(1);
    }
    return {
      key: storyKey(a),
      label,
      levelLabel,
      sources,
      words: sources.reduce((n, s) => n + s.words, 0),
      bytes: sources.reduce((n, s) => n + s.bytes, 0),
    };
  }
  function storyPack(session, text) {
    const budget = window.__aaStoryBudget;
    const cost = (bytes) => Math.ceil(bytes / 3) + 6;
    let used = 40 + cost(new TextEncoder().encode(text).length);
    let blocked = null;
    const entries = [];
    const ordered = [...session.attachments.filter((a) => a.pinned), ...session.attachments.filter((a) => !a.pinned)];
    for (const a of ordered) {
      const cat = storyCatalog(a);
      const wanted = cat.sources.reduce((n, s) => n + cost(s.bytes), 0);
      const entry = {
        key: cat.key,
        label: cat.label,
        status: "included",
        reason: null,
        pinned: a.pinned,
        tokens: wanted,
        wanted,
        firstIncluded: cat.sources[0]?.name ?? null,
        lastIncluded: cat.sources.at(-1)?.name ?? null,
        includedSources: cat.sources.length,
        totalSources: cat.sources.length,
      };
      if (used + wanted > budget) {
        entry.status = "omitted";
        entry.tokens = 0;
        entry.includedSources = 0;
        entry.firstIncluded = null;
        entry.lastIncluded = null;
        if (a.pinned) {
          entry.reason = `pinned, needs about ${wanted} tokens and ${Math.max(0, budget - used)} are left; unpin it or attach less`;
          blocked = blocked ?? `${cat.label} is pinned and does not fit (needs about ${wanted} tokens, ${Math.max(0, budget - used)} left).`;
        } else {
          entry.reason = "over the context budget";
        }
      } else {
        used += wanted;
      }
      entries.push(entry);
    }
    const reserveBy = { auto: 1024, short: 1024, medium: 4096, long: 8192 };
    return {
      model: session.model?.modelId ?? "grok-4.7",
      window: budget + 1024,
      windowIsDefault: false,
      reserve: reserveBy[session.reserve ?? "auto"] ?? 1024,
      budget,
      used: Math.min(used, budget),
      systemTokens: 40,
      historyTokens: 0,
      entries,
      droppedTurns: 0,
      blocked,
    };
  }
  function storyMeta(s) {
    return { id: s.id, title: s.title, updatedAt: s.updatedAt, turns: s.turns.length, kind: s.kind ?? "chat" };
  }
  window.__aaStoryAnswer = window.__aaStoryAnswer ?? ((n) => `Editor note ${n}: the tide scene earns its ending.`);

  const callbacks = new Map();
  const listeners = new Map();
  let cbId = 1;
  let eventId = 1;

  /** `work.json` per book id. A missing entry is a novel (no file). */
  const works = new Map();
  const contactProfile = {
    legalName: "",
    address: "",
    phone: "",
    email: "",
    byline: "",
    surname: "",
    keyword: "",
  };
  window.__setWork = (bookId, work) => works.set(bookId, work);
  window.__snowflakePlans = () =>
    [...storySessions.values()].filter((x) => x.kind === "planning").map((x) => x.plan?.step ?? null);
  function novelWork() {
    return {
      schemaVersion: 1,
      form: "novel",
      levels: {
        group: { label: "Act", use: true },
        title: { label: "Title page", use: true },
        unit: { label: "Chapter", use: true, numbered: true },
        scene: { label: "Scene", use: true },
        section: { label: "Section", use: true },
      },
      lengthScheme: "sfwa",
      nodes: {},
      members: [],
    };
  }

  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      const id = cbId++;
      callbacks.set(id, callback);
      return id;
    },
    convertFileSrc(path) {
      return path;
    },
    metadata: {
      currentWindow: { label: "main" },
      currentWebview: { label: "main" },
    },
    invoke(cmd, args = {}) {
      if (cmd === "compendium_write" && window.__aaSheets.hold) {
        window.__aaSheets.hold = false;
        return new Promise((resolve) => (window.__aaSheets.release = resolve)).then(() => handle(cmd, args));
      }
      try {
        return Promise.resolve(handle(cmd, args ?? {}));
      } catch (e) {
        return Promise.reject(e);
      }
    },
  };

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener() {},
  };

  window.__emitTauri = (event, payload) => {
    for (const listener of listeners.get(event) ?? []) {
      listener.cb?.({ event, id: listener.id, payload });
    }
  };
  window.__tauriListenerCount = (event) => (listeners.get(event) ?? []).length;

  const spell = {
    generateStubNotes: false,
    commitChats: "research",
    defaultModel: null,
    spellEnabled: true,
    spellDialect: "american",
    spellWords: [],
  };

  function spellSettings() {
    return { ...spell, spellWords: spell.spellWords.slice() };
  }

  function handle(cmd, args) {
    switch (cmd) {
      case "plugin:event|listen": {
        const id = eventId++;
        const cb = callbacks.get(args.handler);
        const bucket = listeners.get(args.event) ?? [];
        bucket.push({ id, cb });
        listeners.set(args.event, bucket);
        return id;
      }
      case "plugin:event|unlisten":
        return null;
      case "universe_list_recents": {
        if (Array.isArray(window.__aaRecents)) {
          return window.__aaRecents;
        }
        // Book removes and renames in the open universe show on its shelf.
        const shelved = (row) => ({
          ...row,
          shelves: row.shelves.map((shelf) => ({
            ...shelf,
            books: shelf.books
              .filter((book) => !(row.id === universe.id && removedBooks.has(book.id)))
              .map((book) => {
                const live = row.id === universe.id && universe.books.find((b) => b.id === book.id);
                return live ? { ...book, title: live.title } : book;
              }),
          })),
        });
        // With series in the mock universe, its bookcase follows them, as in Rust.
        if (Array.isArray(universe.series) && universe.series.length) {
          const listed = new Set();
          const titled = (id) => universe.books.find((b) => b.id === id);
          const shelves = universe.series.map((shelf) => ({
            id: shelf.id,
            name: shelf.name,
            books: shelf.bookIds
              .filter((id) => titled(id) && !listed.has(id) && listed.add(id))
              .map((id) => ({ id, title: titled(id).title })),
          }));
          const loose = universe.books.filter((b) => !listed.has(b.id));
          if (loose.length) {
            shelves.push({ id: "", name: "", books: loose.map((b) => ({ id: b.id, title: b.title })) });
          }
          return [{ name: universe.name, id: universe.id, openedAt: "2026-09-10T00:00:00Z", shelves }];
        }
        return [
          {
            name: universe.name,
            id: universe.id,
            openedAt: "2026-09-10T00:00:00Z",
            shelves: [
              {
                name: "",
                books: [
                  { id: "the-wake", title: "The Wake" },
                  { id: "harbor-glass", title: "Harbor Glass" },
                  { id: "night-pilings", title: "Night Pilings" },
                  { id: "under-the-pier", title: "Under the Pier" },
                  { id: "lamps", title: "Lamps" },
                ],
              },
            ],
          },
          {
            name: "Lantern Market",
            id: "u2",
            openedAt: "2026-08-02T15:00:00Z",
            shelves: [
              {
                name: "",
                books: [
                  { id: "the-gate", title: "The Gate" },
                  { id: "salt-ledger", title: "Salt Ledger" },
                  { id: "market-road", title: "Market Road" },
                ],
              },
            ],
          },
          {
            name: "Glass River",
            id: "u3",
            openedAt: "2026-06-18T15:00:00Z",
            shelves: [{ name: "", books: [] }],
          },
        ]
          .filter((row) => !deletedUniverses.has(row.id))
          .map((row) => ({ ...row, name: renamedUniverses.get(row.id) ?? row.name }))
          .map(shelved);
      }
      case "universe_open":
        if (window.__aaHangOpen) {
          return new Promise(() => {});
        }
        if (window.__aaLockOpen) {
          throw {
            code: "locked",
            message:
              "universe locked by desk;AuthorAssist;0.1.0;1 — another AuthorAssist instance, or clear .authorassist/universe.lock",
          };
        }
        return { path: "/tmp/ember-sea", universe };
      case "universe_create":
        return { path: "/tmp/ember-sea", universe };
      case "universe_open_remote": {
        window.__aaRemoteUrls = [...(window.__aaRemoteUrls ?? []), args.url];
        if (window.__aaHangRemote) {
          return new Promise(() => {});
        }
        if (window.__aaRemoteError) {
          throw window.__aaRemoteError;
        }
        return { path: "/tmp/ember-sea", universe };
      }
      case "universe_open_folder":
        window.__aaFolderOpened = args;
        if (window.__aaRemoteError) {
          throw window.__aaRemoteError;
        }
        return { path: "/tmp/ember-sea", universe };
      case "universe_export":
        window.__aaExports = [...(window.__aaExports ?? []), args];
        if (window.__aaExportError && !args.replace) {
          throw window.__aaExportError;
        }
        return `${args.dest}/ember-sea`;
      // Backup settings are app-wide; `__aaS3` and `__aaDrive` seed them.
      case "s3_status":
      case "s3_set": {
        const none = { configured: false, hasKeys: false, endpoint: "", bucket: "", prefix: "", region: "us-east-1" };
        if (cmd === "s3_set") {
          window.__aaS3Saved = args;
          window.__aaS3 = {
            ...args.prefs,
            configured: Boolean(args.prefs.endpoint && args.prefs.bucket),
            hasKeys: Boolean(args.accessKey && args.secretKey) || Boolean(window.__aaS3?.hasKeys),
          };
        }
        return { ...none, ...window.__aaS3 };
      }
      case "drive_status":
        return { signedIn: false, pkceAvailable: true, ...window.__aaDrive };
      case "drive_connect":
        if (window.__aaHangSignIn) {
          return new Promise(() => {});
        }
        if (window.__aaSignInError) {
          throw window.__aaSignInError;
        }
        window.__aaDrive = { signedIn: true, pkceAvailable: true, email: "ada@example.com" };
        return window.__aaDrive;
      case "drive_list":
        return [];
      case "drive_sign_out":
        window.__aaDrive = { signedIn: false, pkceAvailable: true };
        return window.__aaDrive;
      case "s3_list_universes":
      case "drive_list_universes":
        if (window.__aaHangList) {
          return new Promise(() => {});
        }
        if (window.__aaListError) {
          throw window.__aaListError;
        }
        return window.__aaBackups ?? [];
      case "s3_open_universe":
      case "drive_open_universe": {
        window.__aaBackupOpened = [cmd, args];
        if (window.__aaHangRemote) {
          return new Promise(() => {});
        }
        if (window.__aaRemoteError) {
          throw window.__aaRemoteError;
        }
        return { path: "/tmp/ember-sea", universe };
      }
      case "git_https_set": {
        // A test's sign-in refusal ends once credentials are saved.
        if (window.__aaRemoteError?.code === "need-auth") {
          window.__aaRemoteError = null;
        }
        return { hasCreds: true, username: args.username };
      }
      case "universe_current":
        if (window.__aaNoUniverse) {
          throw { code: "no-universe", message: "no universe is open" };
        }
        // A test can stand in for an MCP switch the window did not ask for.
        if (window.__aaCurrent) {
          return { path: "/tmp/switched", universe: { ...universe, ...window.__aaCurrent } };
        }
        return { path: "/tmp/ember-sea", universe };
      case "universe_rename": {
        const name = String(args.name ?? "").trim();
        if (!name) {
          throw { code: "invalid-name", message: "name must not be empty" };
        }
        renamedUniverses.set(args.id, name);
        if (args.id === universe.id) {
          universe.name = name;
        }
        return name;
      }
      case "universe_delete": {
        if (window.__aaRunBusyDelete) {
          throw { code: "job-running", message: "A check is still running." };
        }
        if (window.__aaLockDelete) {
          throw {
            code: "locked",
            message:
              "universe locked by desk;AuthorAssist;0.1.0;1 — another AuthorAssist instance, or clear .authorassist/universe.lock",
          };
        }
        const name = renamedUniverses.get(args.id) ?? universeNames[args.id] ?? "";
        if (String(args.confirmName ?? "").trim() !== name) {
          throw { code: "confirm-name", message: "type the universe's name exactly to delete it" };
        }
        deletedUniverses.add(args.id);
        window.__lastUniverseDelete = args.id;
        return null;
      }
      case "universe_close":
      case "universe_clear_lock":
      case "universe_follow":
        return null;
      case "diag_snapshot":
        return {
          lines: ["mock diagnostics"],
          metrics: {
            jobs: 0,
            jobMs: 0,
            applyOk: 0,
            applyFail: 0,
            syncConflicts: 0,
            nwxErrors: 0,
            sidecarRestarts: 0,
            mcpCalls: 0,
            mcpErrors: 0,
          },
        };
      case "settings_flags_get":
        return flags;
      case "settings_flags_set":
        flags = { ...flags, ...(args.flags ?? {}) };
        return flags;
      case "mcp_connections_list":
        return mcpConnections.map((conn) => ({
          id: conn.id,
          label: conn.label,
          universeId: conn.universeId,
          tools: conn.tools,
          createdAt: conn.createdAt,
        }));
      case "mcp_connection_create": {
        const id = `mcp_${mcpConnections.length + 1}`;
        const token = `aamcp_${"cd".repeat(32)}`;
        const conn = {
          id,
          label: String(args.label ?? ""),
          universeId: String(args.universeId ?? ""),
          tools: args.tools ?? {},
          createdAt: "2026-11-15T00:00:00Z",
          token,
        };
        mcpConnections.push(conn);
        return {
          connection: {
            id: conn.id,
            label: conn.label,
            universeId: conn.universeId,
            tools: conn.tools,
            createdAt: conn.createdAt,
          },
          token,
          command: "authorassist-mcp",
          snippet: JSON.stringify({
            mcpServers: {
              authorassist: {
                command: "authorassist-mcp",
                env: { AUTHORASSIST_MCP_TOKEN: token },
              },
            },
          }),
        };
      }
      case "mcp_connection_reveal": {
        const conn = mcpConnections.find((item) => item.id === args.id);
        if (!conn || !conn.token) {
          throw {
            code: "mcp",
            message: "This connection's token is missing. Revoke it and create a new one.",
          };
        }
        return {
          connection: {
            id: conn.id,
            label: conn.label,
            universeId: conn.universeId,
            tools: conn.tools,
            createdAt: conn.createdAt,
          },
          token: conn.token,
          command: "authorassist-mcp",
          snippet: JSON.stringify({
            mcpServers: {
              authorassist: {
                command: "authorassist-mcp",
                env: { AUTHORASSIST_MCP_TOKEN: conn.token },
              },
            },
          }),
        };
      }
      case "mcp_connection_update": {
        const conn = mcpConnections.find((item) => item.id === args.id);
        if (!conn) {
          throw { code: "mcp", message: "connection was not found" };
        }
        if (args.label != null) {
          conn.label = String(args.label);
        }
        if (args.tools != null) {
          conn.tools = args.tools;
        }
        return {
          id: conn.id,
          label: conn.label,
          universeId: conn.universeId,
          tools: conn.tools,
          createdAt: conn.createdAt,
        };
      }
      case "agent_grants_get":
        return grantsView();
      case "agent_grants_set": {
        if (window.__aaGrantsFail) {
          throw { code: "agent-permissions", message: "The permissions file could not be saved." };
        }
        const store = { ...emptyGrants(), ...args.store };
        const offered = agentOffered[args.surface];
        for (const areas of [store.application, ...Object.values(store.universes), ...Object.values(store.books)]) {
          for (const [area, level] of Object.entries(areas)) {
            if (!offered[area]) throw { code: "agent-permissions", message: `${area} has no agent level here` };
            if (level !== "off" && !offered[area].includes(level)) {
              throw { code: "agent-permissions", message: `${area} does not offer that agent level` };
            }
          }
        }
        agentGrants[args.surface] = structuredClone(store);
        grantsDamaged = [];
        window.__emitTauri("agent:permissions", null);
        return grantsView();
      }
      case "agent_levels": {
        const areas = Object.fromEntries(
          Object.keys(agentOffered.panel).map((area) => [area, agentLevel("panel", area, args.bookId)]),
        );
        return { panel: areas.Planning, mcp: agentLevel("mcp", "Planning", args.bookId), areas };
      }
      case "agent_activity_list":
        return agentActivity.slice().reverse();
      case "agent_activity_undo": {
        const row = agentActivity.find((r) => r.id === args.id);
        if (!row) throw { code: "agent-activity", message: "That action is no longer listed." };
        const refused = row.pages.find((p) => JSON.stringify(readSheet(p.id)) !== row.after?.[p.id]);
        if (row.after && refused) {
          throw {
            code: "undo-conflict",
            message: `“${refused.name}” was changed after this, so nothing was undone. Undo the later change first, or edit the page by hand.`,
          };
        }
        for (const [id, sheet] of Object.entries(row.before ?? {})) {
          if (sheet) window.__aaSheets.put(sheet);
          else window.__aaSheets.remove(id);
        }
        row.undone = true;
        row.keptNotes = row.keeps ?? [];
        window.__emitTauri("agent:activity", null);
        return row;
      }
      case "mcp_connection_revoke": {
        const index = mcpConnections.findIndex((item) => item.id === args.id);
        if (index < 0) {
          throw { code: "mcp", message: "connection was not found" };
        }
        mcpConnections.splice(index, 1);
        return null;
      }
      case "attribution_policy_get":
      case "attribution_policy_set":
        return {
          schemaVersion: 1,
          universeId: universe.id,
          disablePaste: false,
        };
      case "attribution_report": {
        const files = Object.entries(attributionSpans)
          .filter(([path]) => path.startsWith("books/the-wake/content/"))
          .map(([path, spans]) => {
            const text = files_text(path);
            const words = {};
            const scalars = {};
            for (const sp of spans) {
              scalars[sp.source] = (scalars[sp.source] ?? 0) + (sp.end - sp.start);
            }
            const chars = [...text];
            let inWord = false;
            for (let i = 0; i < chars.length; i += 1) {
              const lineStart = i === 0 || chars[i - 1] === "\n";
              const gap = /\s/.test(chars[i]) || (lineStart && chars[i] === "#");
              if (!gap && !inWord) {
                const sp = spans.find((s) => s.start <= i && i < s.end);
                const src = sp ? sp.source : "imported";
                words[src] = (words[src] ?? 0) + 1;
              }
              inWord = !gap;
            }
            const rows = (obj, key) => Object.entries(obj).map(([source, n]) => ({ source, [key]: n }));
            return {
              path,
              handle: path.split("/").pop().replace(/\.nwd$/, ""),
              words: rows(words, "words"),
              scalars: rows(scalars, "scalars"),
              entered: rows({ ...scalars, "tooling-llm": (scalars["tooling-llm"] ?? 0) * 2 }, "scalars"),
              stale: false,
            };
          });
        return { bookId: "the-wake", files };
      }
      case "attribution_observe":
      case "attribution_apply": {
        const path = String(args.path ?? "");
        const body = String(args.body ?? "");
        const len = [...body].length;
        let spans = attributionSpans[path];
        if (cmd === "attribution_observe" && args.reset) {
          spans = [{ start: 0, end: len, source: "imported", checkedAgainstCompendium: false }];
        } else if (!spans) {
          spans = [{ start: 0, end: len, source: "imported", checkedAgainstCompendium: false }];
        }
        if (cmd === "attribution_apply") {
          window.__AA_ATTR_CHANGES__ = [...(window.__AA_ATTR_CHANGES__ ?? []), ...(args.changes ?? [])];
          for (const ch of args.changes ?? []) {
            spans = spliceSpans(spans, ch);
          }
        }
        attributionSpans[path] = spans;
        window.__AA_ATTR_SPANS__ = window.__AA_ATTR_SPANS__ ?? {};
        window.__AA_ATTR_SPANS__[path] = spans.map((sp) => ({ ...sp }));
        return {
          schemaVersion: 1,
          universeId: universe.id,
          bookId: "the-wake",
          path,
          bodyHash: hash(body),
          scalarLen: len,
          spans,
        };
      }
      case "book_delete": {
        const id = String(args.bookId ?? "");
        const idx = universe.books.findIndex((book) => book.id === id || book.slug === id);
        if (idx < 0) {
          throw { code: "unknown-book", message: `book not in universe: ${id}` };
        }
        removedBooks.add(universe.books[idx].id);
        universe.books.splice(idx, 1);
        return null;
      }
      case "series_create": {
        const name = String(args.name ?? "").trim();
        if (!name) {
          throw { code: "invalid-name", message: "name must not be empty" };
        }
        universe.series = [...(universe.series ?? []), { id: `s-${(universe.series ?? []).length + 1}`, name, bookIds: [] }];
        return universe.series;
      }
      case "series_rename": {
        const shelf = (universe.series ?? []).find((row) => row.id === args.seriesId);
        if (!shelf) {
          throw { code: "unknown-series", message: `series not in universe: ${args.seriesId}` };
        }
        shelf.name = String(args.name ?? "").trim();
        return universe.series;
      }
      case "series_remove": {
        universe.series = (universe.series ?? []).filter((row) => row.id !== args.seriesId);
        return universe.series;
      }
      case "series_place_book": {
        const shelves = universe.series ?? [];
        for (const shelf of shelves) {
          shelf.bookIds = shelf.bookIds.filter((id) => id !== args.bookId);
        }
        const shelf = shelves.find((row) => row.id === args.seriesId);
        if (shelf) {
          const at = args.index == null ? shelf.bookIds.length : Math.min(args.index, shelf.bookIds.length);
          shelf.bookIds.splice(at, 0, args.bookId);
        }
        window.__lastBookOrders = universe.books.map((b) => [b.id, b.order]);
        return shelves;
      }
      case "book_rename": {
        const id = String(args.bookId ?? "");
        const title = String(args.title ?? "").trim();
        const book = universe.books.find((row) => row.id === id || row.slug === id);
        if (!book) {
          throw { code: "unknown-book", message: `book not in universe: ${id}` };
        }
        if (!title) {
          throw { code: "invalid-name", message: "name must not be empty" };
        }
        book.title = title;
        window.__lastBookRename = { bookId: book.id, title };
        return { ...book };
      }
      case "book_tree": {
        const known = bookTrees[args.bookId];
        if (known) {
          return known;
        }
        const extra = universe.books.find((book) => book.id === args.bookId);
        if (!extra) {
          return [];
        }
        const root = `root-${extra.id}`;
        return [
          {
            handle: root,
            parent: null,
            order: 0,
            itemType: "ROOT",
            class: "NOVEL",
            name: "Novel",
            rel: null,
            heading: null,
          },
          {
            handle: `chap-${extra.id}`,
            parent: root,
            order: 0,
            itemType: "FILE",
            class: "NOVEL",
            layout: "DOCUMENT",
            name: `${extra.title} chapter`,
            rel: null,
            heading: "H2",
          },
        ];
      }
      case "book_board": {
        const built = buildBoard();
        const work = works.get(String(args.bookId ?? ""));
        if (!work) {
          return built;
        }
        const inUse = ["group", "title", "unit", "scene", "section"].filter(
          (kind) => work.levels[kind].use,
        );
        return {
          ...built,
          form: work.form,
          stored: true,
          levelLabels: work.levels,
          levelsInUse: inUse,
          flat: !work.levels.unit.use,
        };
      }
      case "book_create": {
        const title = String(args.title ?? "").trim();
        const slug = title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "work";
        const book = {
          id: slug,
          slug,
          title,
          order: universe.books.length + 1,
          path: `books/${slug}`,
        };
        universe.books.push(book);
        window.__lastPreset = args.preset ?? null;
        window.__lastPlace = args.place ?? null;
        if (args.place?.after) {
          const ids = universe.books.filter((b) => b.id !== slug).sort((a, b) => a.order - b.order).map((b) => b.id);
          ids.splice(ids.indexOf(args.place.after) + 1, 0, slug);
          for (const b of universe.books) b.order = ids.indexOf(b.id) + 1;
        }
        return book;
      }
      case "contact_profile_get":
        return { ...contactProfile };
      case "contact_profile_set":
        Object.assign(contactProfile, args.profile ?? {});
        return null;
      case "settings_file_summary":
        return window.__aaSettingsSummary ?? {
          methods: ["Snowflake"],
          models: ["xai (grok-4)", "lan (local-model)"],
          backup: "novels",
          hasContact: true,
          notes: [],
        };
      case "settings_file_export":
        window.__lastSettingsExport = { dest: args.dest, contact: args.contact };
        return args.dest;
      case "settings_file_preview":
        if (window.__aaSettingsPreview === "bad") {
          throw { code: "settings-file", message: "That is not an AuthorAssist settings file." };
        }
        return {
          hash: "h1",
          exportedAt: "2026-12-20T09:00:00Z",
          changes: window.__aaSettingsPreview ?? [
            { section: "methods", label: "Snowflake", effect: "change", detail: "Replaces your version on this device." },
            { section: "models", label: "xai", effect: "same", detail: "grok-4" },
            { section: "models", label: "anthropic", effect: "add", detail: "claude-sonnet-5-5" },
            { section: "models", label: "lan", effect: "skip", detail: "This device has a key for it, and the file has a different address (http://10.0.0.9:11434). To change the address, edit it under LLM." },
            { section: "contact", label: "Contact details", effect: "add", detail: "Quill Tester" },
          ],
        };
      case "settings_file_import":
        window.__lastSettingsImport = { src: args.src, hash: args.hash, sections: args.sections };
        return {
          applied: [{ section: "models", label: "anthropic", effect: "add", detail: "claude-sonnet-5-5" }],
          needKeys: ["anthropic"],
        };
      case "installment_last":
        return 0;
      case "installment_export":
        window.__lastInstallment = args.spec ?? null;
        return { files: [`${args.dest}/001-episode.html`], lastNumber: 1 };
      case "manuscript_export":
        window.__lastManuscript = args.spec ?? null;
        return `${args.dest}/manuscript.docx`;
      case "plan_scopes": {
        const b = universe.books.find((x) => x.id === args.bookId);
        return [{ scope: args.bookId, label: b?.title ?? args.bookId, planned: false }];
      }
      case "plan_get":
        return planStatus(String(args.bookId ?? ""));
      case "plan_preview":
        return {
          bookId: String(args.bookId ?? ""),
          sizing: { form: "novel", basisWords: 90000 },
          method: args.method ?? "snowflake",
          packs: [
            MOCK_PACKS.snowflake,
            MOCK_PACKS.revision,
            MOCK_PACKS.misbelief,
            MOCK_PACKS.discovery,
            MOCK_PACKS.shape,
            MOCK_PACKS.custom,
          ],
          shapes: MOCK_SHAPES,
          pickup: [],
          leftAsNotes: [],
          userVersion: packVersions[args.method ?? "snowflake"]?.savedAt ?? null,
          steps: stepsOf(args.method ?? "snowflake").map((d) => ({
            id: d.id,
            number: d.number,
            label: d.label,
            on: !d.optional,
            optional: !!d.optional,
            hours: d.hours,
          })),
          targets: PLAN_TARGETS,
          compiled: false,
          started: plans.has(String(args.bookId ?? "")),
          draft: (() => {
            const items = (bookTrees[String(args.bookId ?? "")] ?? []).filter((i) => i.class === "NOVEL");
            const scenes = items.filter((i) => i.heading === "H3");
            if (!scenes.length) return null;
            return {
              scenes: scenes.length,
              chapters: items.filter((i) => i.heading === "H2").length,
              words: items.reduce((n, i) => n + (i.wordCount ?? 0), 0),
              withSynopsis: 0,
              withPov: 0,
            };
          })(),
        };
      case "plan_start": {
        const spec = args.spec;
        const bookId = String(spec.bookId);
        if (plans.has(bookId)) throw { code: "invalid", message: "this work already has a plan" };
        const items = bookTrees[bookId] ?? (bookTrees[bookId] = []);
        const method = spec.method ?? "snowflake";
        const packSteps = stepsOf(method);
        const on = spec.steps ?? packSteps.filter((d) => !d.optional).map((d) => d.id);
        const next = () => (planSeq++).toString(16).padStart(4, "0") + "a1a1a1a1a";
        const rootHandle = `9${next()}`.slice(0, 13);
        items.push({ handle: rootHandle, parent: null, order: 9, itemType: "ROOT", class: "PLOT", name: "Plot", rel: null, heading: null });
        const folder = `8${next()}`.slice(0, 13);
        items.push({ handle: folder, parent: rootHandle, order: 0, itemType: "FOLDER", class: "PLOT", name: "Plan", rel: null, heading: null });
        const plan = { bookId, method, shape: spec.shape ?? null, steps: {}, notes: {}, custom: [], order: [], ignored: [], folder };
        let order = 0;
        for (const def of packSteps) {
          plan.steps[def.id] = { state: on.includes(def.id) ? "todo" : "off", basedOn: {} };
          if (def.id === "characters") plan.steps[def.id].compendiumIds = [...(spec.compendiumIds ?? [])];
          if (def.note && on.includes(def.id)) {
            const handle = `7${next()}`.slice(0, 13);
            const rel = `books/${bookId}/content/${handle}.nwd`;
            const text = `# ${def.label}\n\n%Synopsis: helper\n\n`;
            files[rel] = { text, hash: hash(text) };
            items.push({
              handle,
              parent: folder,
              order: order++,
              itemType: "FILE",
              class: "PLOT",
              layout: "NOTE",
              name: `${def.number} · ${def.label}`,
              rel,
              heading: "H1",
            });
            plan.notes[def.id] = handle;
          }
        }
        plans.set(bookId, plan);
        if (spec.fromOutline && plan.notes.scenes) mockImportOutline(bookId);
        return planStatus(bookId);
      }
      case "plan_add_step": {
        const plan = plans.get(String(args.bookId));
        const id = `x-${slugify(args.label)}`;
        const handle = `6${(planSeq++).toString(16).padStart(4, "0")}b2b2b2b2`.slice(0, 13);
        const rel = `books/${plan.bookId}/content/${handle}.nwd`;
        const text = `# ${args.label}\n\n`;
        files[rel] = { text, hash: hash(text) };
        bookTrees[plan.bookId].push({ handle, parent: plan.folder, order: 99, itemType: "FILE", class: "PLOT", layout: "NOTE", name: args.label, rel, heading: "H1" });
        plan.custom.push({ id, number: null, label: args.label, note: true, up: [], hours: null, custom: true });
        plan.steps[id] = { state: "todo", basedOn: {}, label: args.label, custom: true };
        plan.notes[id] = handle;
        return planStatus(plan.bookId);
      }
      case "plan_rename_step": {
        const plan = plans.get(String(args.bookId));
        if (args.label) plan.steps[args.step].label = args.label;
        else delete plan.steps[args.step].label;
        return planStatus(plan.bookId);
      }
      case "plan_reorder_steps": {
        const plan = plans.get(String(args.bookId));
        plan.order = args.order.filter((id) => plan.steps[id]);
        return planStatus(plan.bookId);
      }
      case "plan_ignore_check": {
        const plan = plans.get(String(args.bookId));
        plan.ignored = plan.ignored.filter((c) => c !== args.check);
        if (args.ignore) plan.ignored.push(args.check);
        return planStatus(plan.bookId);
      }
      case "plan_still_fine": {
        const plan = plans.get(String(args.bookId));
        const stored = plan.steps[args.step];
        for (const up of Object.keys(stored.basedOn)) stored.basedOn[up] = planHash(plan, up);
        return planStatus(plan.bookId);
      }
      case "plan_pack_versions":
        return [{ pack: MOCK_PACKS.snowflake, user: packVersions.snowflake ?? null }];
      case "plan_pack_save_default": {
        const plan = plans.get(String(args.bookId));
        const method = plan?.method ?? "snowflake";
        const labels = Object.fromEntries(
          Object.entries(plan?.steps ?? {}).filter(([, st]) => st.label).map(([id, st]) => [id, st.label]),
        );
        packVersions[method] = {
          basedOn: method,
          basedOnVersion: 1,
          savedAt: "2026-12-04T12:00:00Z",
          overlay: { labels, on: [], off: [], order: [], added: [], targets: {}, ignoredChecks: [], aims: {}, tests: {} },
          notices: [],
        };
        return { pack: MOCK_PACKS[method], user: packVersions[method] };
      }
      case "plan_pack_reset":
        delete packVersions[args.packId];
        return { pack: MOCK_PACKS[args.packId] ?? MOCK_PACKS.custom, user: null };
      case "plan_set_shape": {
        const plan = plans.get(String(args.bookId));
        plan.shape = args.preset ?? null;
        return planStatus(String(args.bookId));
      }
      case "plan_edit_step": {
        const spec = args.spec;
        const plan = plans.get(String(spec.bookId));
        const stored = plan.steps[spec.step];
        if (spec.aim != null) stored.aim = spec.aim.trim() || null;
        if (spec.tests != null) stored.tests = spec.tests;
        return planStatus(String(spec.bookId));
      }
      case "plan_tests": {
        // Mirrors universe::plan_text for the cases the e2e tests read.
        const plan = plans.get(String(args.bookId));
        const status = planStatus(String(args.bookId));
        const step = status.steps.find((s) => s.id === args.step);
        const labels = Object.fromEntries(status.steps.map((s) => [s.id, s.label]));
        const out = step.reviewOf.map((up) => ({
          id: "upstream.changed",
          level: "warn",
          text: `${labels[up]} changed since you marked this done.`,
        }));
        const text = files[step.noteRel]?.text ?? "";
        const prose = text
          .split("\n")
          .filter((l) => !/^\s*[#%@]/.test(l))
          .join("\n")
          .trim();
        const words = (prose.match(/[\p{L}\p{N}][\p{L}\p{N}'’-]*/gu) ?? []).length;
        // The checks the writer picked (universe::plan_text::picked_checks).
        for (const t of step.tests ?? []) {
          if (t.kind === "nonEmpty") {
            out.push(words > 0
              ? { id: "pick.nonEmpty", level: "ok", text: "Written" }
              : { id: "pick.nonEmpty", level: "warn", text: "You asked for this step to have something written." });
          } else if (t.kind === "words") {
            const bad = (t.min != null && words < t.min) || (t.max != null && words > t.max);
            out.push({ id: "pick.words", level: bad ? "warn" : "ok", text: `${words} words` });
          }
        }
        if (args.step === "scenes") {
          const n = mockSceneRows(text).length;
          out.push(n === 0
            ? { id: "empty", level: "info", text: "No scenes yet. Add a ### heading per scene." }
            : { id: "scenes.rows", level: "ok", text: `${n} ${n === 1 ? "scene" : "scenes"}` });
        } else if (words === 0) {
          out.push({ id: "empty", level: "info", text: "Nothing written yet." });
        } else if (args.step === "sentence") {
          out.push(
            words <= 15
              ? { id: "sentence.length", level: "ok", text: `${words} words` }
              : { id: "sentence.length", level: "warn", text: `${words} words. The method suggests 15 or fewer.` },
          );
          const count = (prose.match(/[^.!?]+([.!?]+|$)/g) ?? []).filter((p) => p.trim()).length;
          out.push(
            count <= 1
              ? { id: "sentence.one", level: "ok", text: "One sentence" }
              : { id: "sentence.one", level: "warn", text: `${count} sentences. The method suggests one.` },
          );
          out.push({ id: "sentence.no-names", level: "ok", text: "No character names" });
        } else {
          out.push({ id: `${args.step}.length`, level: "ok", text: `${words} words` });
        }
        return out.map((c) => ({ ...c, ignored: plan.ignored.includes(c.id) }));
      }
      case "plan_what_changed": {
        const status = planStatus(String(args.bookId));
        const step = status.steps.find((x) => x.id === args.step);
        return {
          step: step.id,
          label: step.label,
          upstream: step.reviewOf.map((up) => {
            const u = status.steps.find((x) => x.id === up);
            return { step: up, label: u.label, before: null, now: files[u.noteRel]?.text ?? "" };
          }),
          downstream: files[step.noteRel]?.text ?? "",
        };
      }
      case "plan_draft_outline": {
        const bookId = String(args.bookId);
        const items = bookTrees[bookId] ?? [];
        return items
          .filter((i) => i.class === "NOVEL" && i.heading === "H3")
          .map((i) => ({
            chapter: items.find((p) => p.handle === i.parent && p.heading === "H2")?.name ?? null,
            title: i.name,
            rel: i.rel ?? `books/${bookId}/content/${i.handle}.nwd`,
            words: i.wordCount ?? 0,
            pov: null,
            synopsis: null,
            rowId: null,
          }));
      }
      case "plan_left_behind": {
        const bookId = String(args.bookId);
        const src = universe.books.find((b) => b.id === bookId)?.versionOf;
        if (!src) return [];
        const rel = sceneNote(bookId);
        const used = rel ? mockSceneRows(files[rel].text).map((r) => r.plan.source) : [];
        return (bookTrees[src] ?? [])
          .filter((i) => i.class === "NOVEL" && i.heading === "H3" && !used.includes(`${src}/${i.handle}`))
          .map((i) => ({ chapter: null, title: i.name, rel: i.rel, words: i.wordCount ?? 0, pov: null, synopsis: null, rowId: null }));
      }
      case "plan_new_version": {
        const spec = args.spec;
        const id = slugify(spec.title);
        const src = universe.books.find((b) => b.id === spec.sourceBookId);
        const book = { id, slug: id, title: spec.title, order: src.order + 1, path: `books/${id}`, versionOf: src.id };
        universe.books.push(book);
        // The source's Novel root is copied with new handles; the title page
        // takes the new title, as in Rust.
        const srcTree = bookTrees[src.id] ?? [];
        const remap = (h) => (h ? `c${h.slice(1)}` : h);
        const copiedDocs = [];
        bookTrees[id] = srcTree
          .filter((item) => item.class === "NOVEL")
          .map((item) => {
            const next = { ...item, handle: remap(item.handle), parent: remap(item.parent) };
            if (item.rel && files[item.rel]) {
              const rel = `books/${id}/content/${next.handle}.nwd`;
              const copied = files[item.rel].text;
              const text = item.heading === "H1" ? copied.replace(/^(#!? ).*$/m, `$1${spec.title}`) : copied;
              files[rel] = { text, hash: hash(text) };
              next.rel = rel;
              if (item.heading === "H1") next.name = spec.title;
              copiedDocs.push({ sourceRel: item.rel, rel, copied, text });
            }
            return next;
          });
        return {
          book,
          // Start its plan the same way plan_start does.
          status: handle("plan_start", { spec: { bookId: id, compendiumIds: [] } }),
          created: [],
          copiedNotes: [],
          copiedDocs,
        };
      }
      case "plan_import_outline":
        return mockImportOutline(String(args.bookId));
      case "plan_row_links": {
        const bookId = String(args.bookId);
        const plan = plans.get(bookId);
        const items = bookTrees[bookId] ?? [];
        return mockSceneRows(files[sceneNote(bookId)].text)
          .filter((r) => r.rowId)
          .map((r) => {
            const h = plan.built?.[r.rowId];
            const item = items.find((i) => i.handle === h);
            return item
              ? { rowId: r.rowId, state: "linked", handle: h, name: item.name, words: item.wordCount ?? null }
              : { rowId: r.rowId, state: "new", handle: null, name: null, words: null };
          });
      }
      case "plan_link_row": {
        const bookId = String(args.bookId);
        const plan = plans.get(bookId);
        plan.built = plan.built ?? {};
        delete plan.built[args.rowId];
        if (args.handle) plan.built[args.rowId] = args.handle;
        return planStatus(bookId);
      }
      case "plan_scene_list": {
        const rel = sceneNote(String(args.bookId));
        return rel ? mockSceneRows(files[rel].text) : [];
      }
      case "plan_set_scene_rows": {
        const rel = sceneNote(String(args.bookId));
        const rows = args.rows.map((r) => ({ ...r, rowId: r.rowId ?? `r${rowSeq++}` }));
        const text = mockRenderRows(rows);
        files[rel] = { text, hash: hash(text) };
        return { rel, text, hash: files[rel].hash };
      }
      case "plan_build_preview": {
        const bookId = String(args.bookId);
        const plan = plans.get(bookId);
        const rows = mockSceneRows(files[sceneNote(bookId)].text);
        const items = [];
        const skipped = [];
        const seen = [];
        for (const r of rows) {
          if (plan.built?.[r.rowId]) {
            skipped.push({ rowId: r.rowId, title: r.title, reason: "already in the outline" });
            continue;
          }
          if (r.chapter && !seen.includes(r.chapter)) {
            seen.push(r.chapter);
            items.push({ kind: "chapter", title: r.chapter, chapter: r.chapter, rowId: null, reuse: false, body: null });
          }
          items.push({
            kind: "scene",
            title: r.title,
            chapter: r.chapter,
            rowId: r.rowId,
            reuse: false,
            body: `### ${r.title}\n\n${r.pov ? `@pov: ${r.pov}\n` : ""}${r.synopsis ? `%Synopsis: ${r.synopsis}\n` : ""}`,
          });
        }
        return {
          bookId,
          items,
          skipped,
          warnings: [],
          chapters: items.filter((i) => i.kind === "chapter").length,
          scenes: items.filter((i) => i.kind === "scene").length,
        };
      }
      case "plan_build_outline": {
        const bookId = String(args.bookId);
        const plan = plans.get(bookId);
        plan.built = plan.built ?? {};
        const rows = mockSceneRows(files[sceneNote(bookId)].text);
        const items = bookTrees[bookId];
        const root = items.find((i) => i.itemType === "ROOT" && i.class === "NOVEL");
        const created = [];
        const scenes = [];
        const chapterOf = {};
        for (const r of rows) {
          if (plan.built[r.rowId]) continue;
          let parent = root.handle;
          if (r.chapter) {
            if (!chapterOf[r.chapter]) {
              const h = `5${(rowSeq++).toString(16).padStart(4, "0")}c3c3c3c3`.slice(0, 13);
              items.push({ handle: h, parent: root.handle, order: 50 + rowSeq, itemType: "FILE", class: "NOVEL", layout: "DOCUMENT", name: r.chapter, rel: `books/${bookId}/content/${h}.nwd`, heading: "H2" });
              files[`books/${bookId}/content/${h}.nwd`] = { text: `## ${r.chapter}\n\n`, hash: hash(`## ${r.chapter}\n\n`) };
              chapterOf[r.chapter] = h;
              created.push(h);
            }
            parent = chapterOf[r.chapter];
          }
          const h = `4${(rowSeq++).toString(16).padStart(4, "0")}d4d4d4d4`.slice(0, 13);
          const rel = `books/${bookId}/content/${h}.nwd`;
          const text = `### ${r.title}\n\n${r.pov ? `@pov: ${r.pov}\n` : ""}${r.synopsis ? `%Synopsis: ${r.synopsis}\n` : ""}`;
          files[rel] = { text, hash: hash(text) };
          items.push({ handle: h, parent, order: 60 + rowSeq, itemType: "FILE", class: "NOVEL", layout: "DOCUMENT", name: r.title, rel, heading: "H3" });
          plan.built[r.rowId] = h;
          created.push(h);
          scenes.push({ rel, handle: h, rowId: r.rowId, head: `### ${r.title}\n\n`, copied: "" });
        }
        return { status: planStatus(bookId), created, scenes, sceneListRel: null };
      }
      case "plan_unbuild": {
        const bookId = String(args.bookId);
        const plan = plans.get(bookId);
        const items = bookTrees[bookId];
        for (const h of args.handles) {
          const i = items.findIndex((x) => x.handle === h);
          if (i >= 0) items.splice(i, 1);
          for (const [row, handle] of Object.entries(plan.built ?? {})) if (handle === h) delete plan.built[row];
        }
        return planStatus(bookId);
      }
      case "plan_set_cast": {
        const plan = plans.get(String(args.bookId));
        plan.steps.characters.compendiumIds = [...new Set(args.ids)];
        return planStatus(plan.bookId);
      }
      case "plan_remove": {
        plans.delete(String(args.bookId));
        return planStatus(String(args.bookId));
      }
      case "plan_set_step": {
        const bookId = String(args.bookId ?? "");
        const plan = plans.get(bookId);
        if (!plan) throw { code: "invalid", message: "this work has no plan" };
        const def = PLAN_STEPS.find((d) => d.id === args.step);
        const stored = plan.steps[args.step];
        stored.state = args.stepState;
        if (args.stepState === "done") {
          stored.basedOn = {};
          for (const up of def.up) {
            const h = planHash(plan, up);
            if (h && plan.steps[up].state !== "off") stored.basedOn[up] = h;
          }
        }
        return planStatus(bookId);
      }
      case "work_get": {
        const id = String(args.bookId ?? "");
        const stored = works.get(id);
        return stored
          ? { bookId: id, stored: true, work: structuredClone(stored), editable: true }
          : { bookId: id, stored: false, work: novelWork(), editable: true };
      }
      case "work_set": {
        const id = String(args.bookId ?? "");
        works.set(id, structuredClone(args.work));
        return { bookId: id, stored: true, work: structuredClone(args.work), editable: true };
      }
      case "release_rows":
        return [];
      case "reading_order":
        return universe.books.map((book, i) => ({
          bookId: book.id,
          title: book.title,
          form: works.get(book.id)?.form ?? "novel",
          storyOrder: book.order,
          releasePosition: i + 1,
        }));
      case "work_status": {
        const id = String(args.bookId ?? "");
        const work = works.get(id) ?? novelWork();
        return {
          bookId: id,
          stored: works.has(id),
          form: work.form,
          countedWords: 0,
          levels: work.levels,
          publishedEdits: [],
        };
      }
      case "holdings_tree":
        return {
          present: holdings.present,
          items: holdings.items.map((item) => ({ ...item })),
        };
      case "holdings_departure":
        return [];
      case "holdings_create_collection": {
        const root = ensureHoldingsRoot();
        const name = String(args.name ?? "").trim();
        if (!name) {
          throw { code: "invalid-name", message: "name required" };
        }
        const siblings = holdings.items.filter((item) => item.parent === root.handle);
        const item = {
          handle: mintHandle(),
          parent: root.handle,
          order: siblings.length,
          itemType: "FOLDER",
          class: "NOVEL",
          name,
          rel: null,
          heading: null,
          description: "",
        };
        holdings.items.push(item);
        return item;
      }
      case "holdings_create_snippet": {
        const root = ensureHoldingsRoot();
        const parent = String(args.parent ?? "");
        const collection = holdings.items.find((item) => item.handle === parent);
        if (!collection || collection.parent !== root.handle || collection.itemType !== "FOLDER") {
          throw { code: "invalid-name", message: "Choose a collection in Holdings" };
        }
        const name = String(args.name ?? "").trim() || "Snippet";
        const siblings = holdings.items.filter((item) => item.parent === parent);
        const handle = mintHandle();
        const rel = `holdings/content/${handle}.nwd`;
        const text = `### ${name}\n\n`;
        files[rel] = { text, hash: hash(text) };
        const item = {
          handle,
          parent,
          order: siblings.length,
          itemType: "FILE",
          class: "NOVEL",
          layout: "DOCUMENT",
          name,
          rel,
          heading: "H3",
          description: "",
        };
        holdings.items.push(item);
        return item;
      }
      case "holdings_set_aside": {
        const collection = String(args.collection ?? "");
        const folder = holdings.items.find((item) => item.handle === collection);
        if (!folder || folder.itemType !== "FOLDER") {
          throw { code: "invalid-name", message: "Choose a collection in Holdings" };
        }
        const nodes = subtreeNodes(tree, args.handle);
        if (nodes.length === 0 || nodes[0].itemType !== "FILE") {
          throw { code: "invalid-name", message: "only a document can move" };
        }
        const map = new Map();
        for (const node of nodes) {
          map.set(node.handle, mintHandle());
        }
        const siblings = holdings.items.filter((item) => item.parent === collection);
        nodes.forEach((node, index) => {
          const handle = map.get(node.handle);
          const parent = index === 0 ? collection : map.get(node.parent);
          const rel = node.itemType === "FILE" ? `holdings/content/${handle}.nwd` : null;
          if (rel && node.rel && files[node.rel]) {
            files[rel] = { text: files[node.rel].text, hash: files[node.rel].hash };
          }
          holdings.items.push({
            handle,
            parent,
            order: index === 0 ? siblings.length : node.order,
            itemType: node.itemType,
            class: node.class,
            layout: node.layout ?? null,
            name: node.name,
            rel,
            heading: node.heading ?? null,
            description: blurbs[node.handle] || "",
          });
        });
        const doomed = new Set(nodes.map((node) => node.handle));
        for (let i = tree.length - 1; i >= 0; i -= 1) {
          if (doomed.has(tree[i].handle)) {
            tree.splice(i, 1);
          }
        }
        return null;
      }
      case "holdings_book_from_collection": {
        const collection = String(args.collection ?? "");
        const title = String(args.title ?? "").trim();
        if (!title) {
          throw { code: "invalid-name", message: "name required" };
        }
        const root = holdings.items.find((item) => item.itemType === "ROOT" && item.class === "NOVEL");
        const folder = holdings.items.find((item) => item.handle === collection);
        if (!root || !folder || folder.itemType !== "FOLDER" || folder.parent !== root.handle) {
          throw { code: "invalid-name", message: "Choose a collection in Holdings" };
        }
        const slug = slugify(title);
        if (universe.books.some((book) => book.id === slug || book.slug === slug)) {
          throw { code: "already-exists", message: slug };
        }
        const bookRoot = mintHandle();
        const titleHandle = mintHandle();
        const titleRel = `books/${slug}/content/${titleHandle}.nwd`;
        const titleText = `# ${title}\n\n`;
        files[titleRel] = { text: titleText, hash: hash(titleText) };
        const items = [
          {
            handle: bookRoot,
            parent: null,
            order: 0,
            itemType: "ROOT",
            class: "NOVEL",
            name: "Novel",
            rel: null,
            heading: null,
          },
          {
            handle: titleHandle,
            parent: bookRoot,
            order: 0,
            itemType: "FILE",
            class: "NOVEL",
            layout: "DOCUMENT",
            name: title,
            rel: titleRel,
            heading: "H1",
          },
        ];
        const map = new Map();
        function adopt(node, parent, order) {
          const handle = mintHandle();
          map.set(node.handle, handle);
          const rel = node.itemType === "FILE" ? `books/${slug}/content/${handle}.nwd` : null;
          if (rel && node.rel && files[node.rel]) {
            files[rel] = { text: files[node.rel].text, hash: files[node.rel].hash };
            delete files[node.rel];
          }
          items.push({
            handle,
            parent,
            order,
            itemType: node.itemType,
            class: node.class,
            layout: node.layout ?? null,
            name: node.name,
            rel,
            heading: node.heading ?? null,
          });
          const nested = holdings.items
            .filter((item) => item.parent === node.handle)
            .sort((a, b) => a.order - b.order);
          nested.forEach((child) => adopt(child, handle, child.order));
        }
        const kids = holdings.items
          .filter((item) => item.parent === collection)
          .sort((a, b) => a.order - b.order);
        kids.forEach((kid, index) => adopt(kid, bookRoot, index + 1));
        const doomed = new Set();
        function mark(handle) {
          doomed.add(handle);
          holdings.items.filter((item) => item.parent === handle).forEach((item) => mark(item.handle));
        }
        mark(collection);
        holdings.items = holdings.items.filter((item) => !doomed.has(item.handle));
        bookTrees[slug] = items;
        const book = {
          id: slug,
          slug,
          title,
          order: universe.books.length + 1,
          path: `books/${slug}`,
        };
        universe.books.push(book);
        return book;
      }
      case "holdings_move_to_book":
      case "holdings_delete":
      case "holdings_empty_trash":
        return null;
      case "item_move": {
        const moved = tree.find((item) => item.handle === args.handle);
        window.__lastItemMove = {
          bookId: args.bookId,
          handle: args.handle,
          newParent: args.newParent,
          newOrder: args.newOrder,
        };
        if (moved) {
          moved.parent = args.newParent || null;
          const sibs = tree
            .filter((item) => (item.parent ?? null) === moved.parent && item.handle !== moved.handle)
            .sort((a, b) => a.order - b.order);
          const idx = Math.max(0, Math.min(sibs.length, Number(args.newOrder)));
          sibs.splice(idx, 0, moved);
          sibs.forEach((item, index) => {
            item.order = index;
          });
        }
        return null;
      }
      case "item_create": {
        const spec = args.spec ?? {};
        const parent = spec.parent ?? null;
        const siblings = tree.filter((t) => (t.parent ?? null) === parent);
        const handle = (tree.length + 10).toString(16).padStart(13, "0");
        const rel =
          spec.itemType === "FILE"
            ? `books/${args.bookId}/content/${handle}.nwd`
            : null;
        const item = {
          handle,
          parent,
          order: siblings.length,
          itemType: spec.itemType,
          class: spec.class,
          layout: spec.layout ?? null,
          name: spec.name,
          rel,
          heading: spec.heading ?? null,
        };
        tree.push(item);
        if (rel) {
          const body = `# ${spec.name}\n\n`;
          files[rel] = { text: body, hash: hash(body) };
        }
        return item;
      }
      case "item_split": {
        const spec = args.spec ?? {};
        const current = tree.find((t) => t.handle === spec.handle);
        const root = tree.find((t) => t.itemType === "ROOT") ?? tree[0];
        const parent =
          spec.kind === "scene" ? (current?.parent ?? root.handle) : root.handle;
        const handle = (tree.length + 20).toString(16).padStart(13, "0");
        if (spec.kind === "act") {
          tree.push({
            handle: `${handle}f`,
            parent: root.handle,
            order: tree.length,
            itemType: "FOLDER",
            class: "NOVEL",
            name: spec.name,
            rel: null,
            heading: null,
          });
        }
        const rel = `books/the-wake/content/${handle}.nwd`;
        const heading = spec.kind === "scene" ? "H3" : "H2";
        const item = {
          handle,
          parent: spec.kind === "act" ? `${handle}f` : parent,
          order: tree.length,
          itemType: "FILE",
          class: "NOVEL",
          layout: "DOCUMENT",
          name: spec.name,
          rel,
          heading,
        };
        tree.push(item);
        if (current?.rel && files[current.rel]) {
          files[current.rel] = { text: spec.above, hash: hash(spec.above) };
        }
        files[rel] = { text: spec.below, hash: hash(spec.below) };
        window.__lastItemSplit = spec;
        return { item, hash: hash(spec.above ?? "") };
      }
      case "replica_grep": {
        const root = String(args.path ?? "");
        if (root.includes("..") || root.startsWith("/")) {
          throw { code: "path-escape", message: "path escapes the universe" };
        }
        if (args.pattern === "pilings") {
          return [{ path: sceneRel, line: 3, snippet: "The tide pulled at the pilings." }];
        }
        return [];
      }
      case "compendium_as_of":
        return {
          bookTitle: "The Wake",
          known: false,
          facts: [
            { id: "test", type: "character", name: "test", line: "home: the harbor" },
          ],
        };
      case "book_get_index":
        return {
          schemaVersion: 1,
          bookId: "the-wake",
          bookOrder: 1,
          scenes: [],
          tags: [],
          diagnostics: [],
        };
      case "book_list_tags":
        return [];
      case "nwd_read": {
        const file = files[args.rel];
        if (!file) {
          throw { code: "not-found", message: args.rel };
        }
        return { rel: args.rel, text: file.text, hash: file.hash };
      }
      case "nwd_write": {
        const file = files[args.rel];
        if (!file) {
          throw { code: "not-found", message: args.rel };
        }
        if (window.__aaFailWrites || window.__aaFailNextWrite) {
          window.__aaFailNextWrite = false;
          throw { code: "stale", message: args.rel };
        }
        if (file.hash !== args.expectedHash) {
          throw { code: "stale", message: args.rel };
        }
        file.text = args.contents;
        file.hash = hash(args.contents);
        return { hash: file.hash };
      }
      case "orphans_list":
        return [];
      case "patch_list":
        return patches;
      case "patch_preview": {
        const record = patches.find((p) => p.id === args.id);
        if (!record) {
          throw { code: "unknown-patch", message: String(args.id) };
        }
        const originals = record.files.map((f) => {
          const file = files[f.path] ?? { text: "", hash: hash("") };
          return { path: f.path, text: file.text, hash: file.hash, missing: !files[f.path] };
        });
        return { record, originals };
      }
      case "patch_apply": {
        const rec = patches.find((p) => p.id === args.id);
        if (rec) {
          rec.status = "accepted";
          const touched = [];
          for (const f of rec.files ?? []) {
            if (applySheetFile(f)) {
              touched.push(f.path);
              continue;
            }
            const resolved = (args.resolvedFiles ?? []).find((r) => r.path === f.path);
            const text = resolved ? resolved.text : f.proposedText;
            if (files[f.path]) {
              files[f.path].text = text;
              files[f.path].hash = hash(text);
              touched.push(f.path);
            }
          }
          if (touched.length > 0) {
            window.__emitTauri("doc:replaced", { paths: touched });
          }
        }
        return { hash: "ok" };
      }
      case "patch_apply_remaining": {
        const paths = [];
        for (const f of patches.filter((p) => p.status === "pending").flatMap((p) => p.files ?? [])) {
          if (applySheetFile(f)) paths.push(f.path);
        }
        const ids = patches.filter((p) => p.status !== "stale").map((p) => p.id);
        for (let i = patches.length - 1; i >= 0; i--) {
          if (patches[i].status !== "stale") {
            patches.splice(i, 1);
          }
        }
        if (!sheets["irene-adler"]) {
          const name = "Irene Adler";
          const slug = "irene-adler";
          const nwdRel = "compendium/characters/irene-adler.nwd";
          const body = defaultNwd(name);
          files[nwdRel] = { text: body, hash: hash(body) };
          sheets[slug] = {
            schemaVersion: 1,
            id: slug,
            type: "character",
            name,
            slug,
            nwd: nwdRel,
            aliases: ["the woman"],
            tags: ["Irene"],
            includeInAi: true,
            fields: defaultFields("character"),
            relations: [],
            progressions: [],
          };
        }
        if (paths.length > 0) {
          window.__emitTauri("doc:replaced", { paths });
        }
        return {
          accepted: ids.length,
          skippedStale: 0,
          ids,
          paths: [
            "compendium/characters/irene-adler.json",
            "compendium/characters/irene-adler.nwd",
          ],
        };
      }
      case "patch_reject": {
        const rec = patches.find((p) => p.id === args.id);
        if (rec) {
          rec.status = "rejected";
        }
        return null;
      }
      case "chats_list_imported":
        return [];
      case "job_status":
        return { running: false, syncing: false, frozen: [] };
      case "sync_status":
        return {
          chip: "off",
          identityNeeded: false,
          dirty: false,
          conflicts: [],
        };
      case "github_status":
        return { signedIn: false, deviceFlowAvailable: false };
      case "git_https_status":
        return { hasCreds: false };
      case "git_ssh_status":
        return {
          hasKey: false,
          hasPassphrase: false,
          usesAgent: true,
          readsSystemKnownHosts: true,
          trustedHosts: window.__sshTrusted ?? [],
        };
      case "git_ssh_pending_host":
        return window.__sshPending ?? null;
      case "git_ssh_trust_host": {
        const pending = window.__sshPending;
        if (!pending || pending.fingerprint !== args.fingerprint) {
          throw { code: "settings", message: "fingerprint does not match" };
        }
        window.__sshTrusted = [...(window.__sshTrusted ?? []), pending];
        window.__sshPending = null;
        return {
          hasKey: false,
          hasPassphrase: false,
          usesAgent: true,
          readsSystemKnownHosts: true,
          trustedHosts: window.__sshTrusted,
        };
      }
      case "settings_provider_status":
        return { provider: "xai", modelId: "grok-4", hasKey: true, mcpAvailable: true };
      case "settings_provider_test":
        return {
          provider: "xai",
          modelId: "grok-4",
          hasKey: true,
          mcpAvailable: true,
          toolCheck: "called",
        };
      case "outside_servers_list":
        return readRegistry().map(publicServer);
      case "outside_server_preview":
        return previewOf(args.draft || {});
      case "outside_server_save": {
        const preview = assertConsent(args.draft || {}, args.consent);
        const draft = args.draft || {};
        const server = publicServer({
          id: `mcs_e2e_${readRegistry().length + 1}`,
          label: String(draft.label || "").trim(),
          command: preview.command,
          args: preview.args,
          envNames: preview.envNames,
          enabled: draft.enabled !== false,
          jobs: draft.jobs || ["workshop"],
          timeoutSecs: draft.timeoutSecs || 60,
          approval: draft.approval === "each-call" ? "each-call" : "per-job",
          tools: [],
        });
        const next = readRegistry();
        next.push(server);
        writeRegistry(next);
        return server;
      }
      case "outside_server_replace": {
        const preview = assertConsent(args.draft || {}, args.consent);
        const next = readRegistry();
        const server = next.find((item) => item.id === args.id);
        if (!server) {
          throw { code: "mcp-client", message: "outside MCP server not found" };
        }
        const draft = args.draft || {};
        const commandChanged =
          server.command !== preview.command ||
          JSON.stringify(server.args || []) !== JSON.stringify(preview.args) ||
          JSON.stringify(server.envNames || []) !== JSON.stringify(preview.envNames);
        server.label = String(draft.label || "").trim();
        server.command = preview.command;
        server.args = preview.args;
        server.envNames = preview.envNames;
        server.enabled = draft.enabled !== false;
        server.jobs = draft.jobs || ["workshop"];
        server.timeoutSecs = draft.timeoutSecs || 60;
        server.approval = draft.approval === "each-call" ? "each-call" : "per-job";
        if (commandChanged) {
          server.tools = [];
        }
        writeRegistry(next);
        return publicServer(server);
      }
      case "outside_server_probe": {
        const server = readRegistry().find((item) => item.id === args.id);
        if (!server) {
          throw { code: "mcp-client", message: "outside MCP server not found" };
        }
        const pinned = (server.tools || []).some((tool) => tool.name === "moon");
        return [
          {
            name: "moon",
            description: "Moon phase for a date.",
            inputSchema: { type: "object", properties: { date: { type: "string" } } },
            sha256: (pinned ? "b" : "a").repeat(64),
          },
          {
            name: "tide",
            description: "Tide table for a port.",
            inputSchema: { type: "object", properties: { port: { type: "string" } } },
            sha256: "c".repeat(64),
          },
        ];
      }
      case "outside_server_approve": {
        const next = readRegistry();
        const server = next.find((item) => item.id === args.id);
        if (!server) {
          throw { code: "mcp-client", message: "outside MCP server not found" };
        }
        server.tools = (args.tools || []).map((tool) => ({ name: tool.name, sha256: tool.sha256 }));
        writeRegistry(next);
        return publicServer(server);
      }
      case "outside_server_remove": {
        writeRegistry(readRegistry().filter((item) => item.id !== args.id));
        return null;
      }
      case "job_tool_approve":
        return null;
      case "outside_tools_list": {
        const saved = localStorage.getItem(REGISTRY_KEY);
        if (saved) {
          if (!flags.mcpClient) {
            return [];
          }
          const choices = [];
          for (const server of readRegistry()) {
            if (server.enabled === false || !(server.jobs || []).includes("workshop")) {
              continue;
            }
            for (const tool of server.tools || []) {
              choices.push({
                id: `${server.id}/${tool.name}`,
                serverLabel: server.label,
                tool: tool.name,
              });
            }
          }
          return choices;
        }
        return flags.mcpClient ? outsideTools : [];
      }
      case "job_start":
        window.__AA_LAST_JOB__ = args.spec;
        return { id: "job_test", frozen: [] };
      case "story_sessions_list":
        return [...storySessions.values()].map(storyMeta).reverse();
      case "story_session_create": {
        const id = `story_${storySeq++}`;
        const s = {
          schemaVersion: 1,
          id,
          title: args.title || "Story chat",
          createdAt: "2026-11-30T12:00:00Z",
          updatedAt: `2026-11-30T12:00:${String(storySeq).padStart(2, "0")}Z`,
          attachments: args.attachments ?? [],
          anchor: { bookId: null, handle: null, published: false, chosen: false },
          outsideTools: [],
          kind: args.kind ?? "chat",
          model: null,
          reserve: "auto",
          plan: (args.kind === "planning" || args.kind === "snowflake") ? (args.plan ?? null) : null,
          turns: [],
        };
        if (s.kind === "workshop" && !flags.workshopEnabled) {
          throw { code: "workshop-disabled", message: "Workshop is off in Settings → This install." };
        }
        storySessions.set(id, s);
        return structuredClone(s);
      }
      case "story_session_set_plan": {
        const s = storySessions.get(args.id);
        s.plan = args.plan ?? null;
        return structuredClone(s);
      }
      case "story_session_load": {
        const s = storySessions.get(args.id);
        if (!s) throw { code: "io", message: "no such session" };
        return structuredClone(s);
      }
      case "story_session_set_context": {
        const s = storySessions.get(args.id);
        s.attachments = args.attachments ?? [];
        s.anchor = args.anchor ?? s.anchor;
        s.outsideTools = args.outsideTools ?? [];
        return structuredClone(s);
      }
      case "story_session_rename": {
        const s = storySessions.get(args.id);
        s.title = args.title;
        return structuredClone(s);
      }
      case "story_session_delete":
        storySessions.delete(args.id);
        return null;
      case "story_sources":
        return storyCatalog(args.attachment);
      case "story_model_window":
        return sessionWindow(args.sessionId ? storySessions.get(args.sessionId) : null);
      case "story_session_set_model": {
        const s = storySessions.get(args.id);
        if (args.model && !window.__aaProviders.some((p) => p.provider === args.model.provider)) {
          throw { code: "settings", message: `${args.model.provider} is not a saved provider.` };
        }
        s.model = args.model && args.model.modelId ? args.model : null;
        s.reserve = args.reserve ?? "auto";
        window.__AA_LAST_SET_MODEL__ = { ...args };
        return structuredClone(s);
      }
      case "story_set_window": {
        const p = window.__aaProviders.find((x) => x.provider === args.provider);
        if (!p) throw { code: "settings", message: "not a saved provider" };
        if (args.window != null && args.window < 1024) throw { code: "settings", message: "too small" };
        if (args.model === p.modelId) {
          p.contextWindow = args.window ?? null;
        } else {
          p.modelWindows = { ...(p.modelWindows ?? {}) };
          if (args.window == null) delete p.modelWindows[args.model];
          else p.modelWindows[args.model] = args.window;
        }
        return providerWindow(args.provider, args.model);
      }
      case "settings_providers_list":
        return structuredClone(window.__aaProviders);
      case "settings_provider_save": {
        const c = args.config;
        const rest = window.__aaProviders.filter((p) => p.provider !== c.provider);
        const was = window.__aaProviders.find((p) => p.provider === c.provider);
        window.__aaProviders = [
          ...rest,
          { provider: c.provider, modelId: c.modelId || was?.modelId || "", hasKey: Boolean(c.apiKey) || was?.hasKey || Boolean(c.baseUrl), isDefault: was?.isDefault ?? false, recentModels: was?.recentModels ?? [], modelWindows: was?.modelWindows ?? {}, mcpAvailable: true, baseUrl: c.baseUrl ?? was?.baseUrl ?? null, apiFamily: c.apiFamily ?? was?.apiFamily ?? null },
        ].sort((a, b) => Number(b.isDefault) - Number(a.isDefault));
        return structuredClone(window.__aaProviders);
      }
      case "settings_provider_make_default":
        window.__aaProviders = window.__aaProviders
          .map((p) => ({ ...p, isDefault: p.provider === args.provider }))
          .sort((a, b) => Number(b.isDefault) - Number(a.isDefault));
        return structuredClone(window.__aaProviders);
      case "settings_provider_remove":
        if (window.__aaProviders.find((p) => p.provider === args.provider)?.isDefault) {
          throw { code: "settings", message: "Make another provider the default before removing this one." };
        }
        window.__aaProviders = window.__aaProviders.filter((p) => p.provider !== args.provider);
        return structuredClone(window.__aaProviders);
      case "rewrite_selection": {
        const req = args.request;
        window.__AA_LAST_REWRITE__ = structuredClone(req);
        if (!/^books\/[^/]+\/content\/[^/]+\.nwd$/.test(req.path)) {
          throw { code: "rewrite", message: "Rewrite works on manuscript documents, not Compendium sheets." };
        }
        const text = window.__aaRewriteAnswer(req);
        const words = (t) => t.split(/\s+/).filter(Boolean).length;
        const sw = words(req.selection);
        const rw = words(text);
        window.__aaRewriteAborted = false;
        return new Promise((resolve, reject) =>
          setTimeout(() => {
            if (window.__aaRewriteAborted) {
              window.__aaRewriteAborted = false;
              reject({ code: "cancelled", message: "Rewrite stopped." });
              return;
            }
            resolve({
              text,
              selectionWords: sw,
              resultWords: rw,
              lengthWarning: rw > sw * 2 ? `The rewrite has ${rw} words for ${sw} selected, more than twice as many.` : null,
              provider: "xai",
              model: "grok-4.7",
            });
          }, window.__aaRewriteDelay ?? 20),
        );
      }
      case "rewrite_abort":
        window.__aaRewriteAborted = true;
        return null;
      case "story_preview":
        return storyPack(storySessions.get(args.sessionId), args.text ?? "");
      case "story_outside_tools":
        if ((args.kind ?? "chat") === "workshop") {
          return handle("outside_tools_list", {});
        }
        return (window.__aaStoryTools ?? {})[args.kind ?? "chat"] ?? [];
      case "story_abort":
        return null;
      case "story_send": {
        const s = storySessions.get(args.sessionId);
        const report = storyPack(s, args.text ?? "");
        if (report.blocked) {
          return report;
        }
        const summarize = args.intent === "summarize" || args.intent === "summarize-rows";
        window.__AA_LAST_STORY_SEND__ = {
          ...args,
          kind: s.kind,
          outsideTools: [...s.outsideTools],
          attachments: s.attachments,
        };
        s.turns.push({ id: `t${s.turns.length + 1}`, role: "writer", text: args.text, at: "2026-11-30T12:01:00Z", report: null, proposals: [], applied: [], error: null });
        const n = s.turns.filter((t) => t.role === "editor").length + 1;
        const answer = summarize
          ? "A harbor navigator guides one last run. Queued for the One sentence note."
          : window.__aaStoryAnswer(n);
        const proposals = summarize ? ["pat_summarize"] : [];
        if (summarize && !patches.some((p) => p.id === "pat_summarize")) {
          patches.push({
            schemaVersion: 1,
            id: "pat_summarize",
            createdAt: "2026-11-30T12:01:05Z",
            job: "plan",
            status: "pending",
            kind: "manuscript",
            files: [
              {
                path: sceneRel,
                baseHash: hash(sceneText),
                proposedText: "# One sentence\n\nA harbor navigator guides one last run.\n",
                newFile: false,
                deleteFile: false,
              },
            ],
            summary: "One sentence from the draft",
            author: "agent",
          });
        }
        setTimeout(() => {
          window.__emitTauri("story:event", { type: "pack", sessionId: s.id, report });
          window.__emitTauri("story:event", { type: "delta", sessionId: s.id, delta: answer });
          const change = args.levels?.Compendium === "act" ? window.__aaAgentChange : null;
          const applied = change ? [window.__aaSheets.act({ ...change, who: s.title })] : [];
          const turn = { id: `t${s.turns.length + 1}`, role: "editor", text: answer, at: "2026-11-30T12:01:05Z", report, proposals, applied, error: null };
          s.turns.push(turn);
          s.updatedAt = `2026-11-30T12:02:${String(s.turns.length).padStart(2, "0")}Z`;
          window.__emitTauri("story:event", { type: "end", sessionId: s.id, turn, error: null });
        }, window.__aaStoryDelay ?? 30);
        return report;
      }
      case "compendium_list":
        return Object.values(sheets).map(metaOf);
      case "compendium_read":
        return readSheet(args.id);
      case "compendium_create": {
        const type = args.type || "character";
        const name = String(args.name ?? "").trim();
        if (!name) {
          throw { code: "invalid-name", message: "Name required" };
        }
        const slug = slugify(name);
        if (sheets[slug]) {
          throw { code: "already-exists", message: slug };
        }
        const folder =
          { character: "characters", location: "locations", object: "objects", lore: "lore" }[
            type
          ] ?? `custom/${slugify(type)}`;
        const nwdRel = `compendium/${folder}/${slug}.nwd`;
        const body = defaultNwd(name);
        files[nwdRel] = { text: body, hash: hash(body) };
        const now = "2026-09-10T12:00:00Z";
        sheets[slug] = {
          schemaVersion: 1,
          id: slug,
          type,
          name,
          slug,
          nwd: nwdRel,
          aliases: [],
          tags: [name.split(/\s+/)[0]],
          includeInAi: true,
          fields: defaultFields(type),
          relations: [],
          progressions: [],
          createdAt: now,
          updatedAt: now,
        };
        return readSheet(slug);
      }
      case "compendium_write": {
        const entry = JSON.parse(JSON.stringify(args.entry));
        const disk = sheets[entry?.id];
        if (!disk) {
          throw { code: "unknown-compendium", message: String(entry?.id) };
        }
        if (readSheet(entry.id).entryHash !== args.expectedEntryHash) {
          throw { code: "stale", message: disk.nwd.replace(/\.nwd$/, ".json") };
        }
        sheets[entry.id] = { ...entry, updatedAt: "2026-09-10T12:01:00Z" };
        window.__aaSheets.writes += 1;
        // The watcher reports the window's own save too.
        window.__emitTauri("fs:changed", { paths: [entry.nwd.replace(/\.nwd$/, ".json")] });
        return { hash: readSheet(entry.id).entryHash };
      }
      case "compendium_write_text": {
        const sheet = readSheet(args.id);
        if (sheet.hash !== args.expectedHash) {
          throw { code: "stale", message: sheet.entry.nwd };
        }
        files[sheet.entry.nwd] = { text: args.nwd, hash: hash(args.nwd) };
        return { hash: hash(args.nwd) };
      }
      case "compendium_set_image": {
        const sheet = readSheet(args.id);
        if (sheet.entryHash !== args.expectedEntryHash) {
          throw { code: "stale", message: sheet.entry.nwd };
        }
        const rel = sheet.entry.nwd.replace(/\.nwd$/, ".png");
        sheets[args.id] = { ...sheet.entry, image: { ...(sheet.entry.image ?? {}), rel } };
        window.__emitTauri("fs:changed", { paths: [rel, sheet.entry.nwd.replace(/\.nwd$/, ".json")] });
        return readSheet(args.id);
      }
      case "compendium_restore": {
        const entry = JSON.parse(JSON.stringify(args.entry));
        if (sheets[entry.id]) {
          throw { code: "already-exists", message: entry.nwd };
        }
        sheets[entry.id] = entry;
        files[entry.nwd] = files[entry.nwd] ?? { text: args.nwd, hash: hash(args.nwd) };
        return readSheet(entry.id);
      }
      case "compendium_delete": {
        const entry = sheets[args.id];
        if (entry) {
          delete files[entry.nwd];
          delete sheets[args.id];
        }
        return null;
      }
      case "compendium_resolve": {
        const entry = sheets[args.id];
        return { id: args.id, bookId: args.bookId, fields: entry?.fields ?? {} };
      }
      case "compendium_image_abs":
        return null;
      case "plugin:dialog|save":
        return "/tmp/ember-export.md";
      case "plugin:dialog|open": {
        const opts = args.options ?? {};
        if (opts.directory) {
          return "/tmp/ember-export";
        }
        const filters = opts.filters ?? [];
        const image = filters.some((filter) =>
          (filter.extensions ?? []).some((ext) =>
            ["png", "jpg", "jpeg", "webp", "gif"].includes(ext),
          ),
        );
        if (image) {
          return "/tmp/ember-cover.png";
        }
        return window.__aaImportPick ?? "/tmp/wake.md";
      }
      case "epub_export":
        window.__lastEpubExport = { bookId: args.bookId, dest: args.dest, language: args.language };
        return {
          epub: `${args.dest ?? "/tmp/ember-export"}/the-wake.epub`,
          warnings: ["Picture in Harbor night was left out of the ebook."],
        };
      case "interchange_export": {
        window.__lastInterchangeExport = {
          format: args.format,
          dest: args.dest,
          keys: args.keys ?? [],
          ...(args.page ? { page: args.page } : {}),
          ...(args.language ? { language: args.language } : {}),
          ...(args.subtitle ? { subtitle: args.subtitle } : {}),
        };
        return args.dest ?? "/tmp/ember-export";
      }
      case "interchange_preview": {
        // A test names its own answer per source: a title or a failure, after a delay.
        const planned = window.__aaImportPreviews?.[args.src];
        if (planned) {
          return new Promise((resolve, reject) => {
            setTimeout(() => {
              if (planned.error) {
                reject({ code: "io", message: planned.error });
                return;
              }
              resolve({
                title: planned.title ?? null,
                chapters: [{ name: planned.title ?? "Chapter", words: 1, scenes: [] }],
                hasScenes: false,
              });
            }, planned.delay ?? 0);
          });
        }
        return {
          title: "The Wake",
          chapters: [
            { name: "Harbor", words: 12, scenes: [] },
            { name: "Night", words: 8, scenes: [] },
          ],
          hasScenes: false,
          ...(args.format === "docx"
            ? { leftOut: { comments: 3, deletions: 2, pictures: 1 } }
            : args.format === "odt"
              ? { leftOut: { comments: 1, deletions: 0, pictures: 0 } }
              : {}),
        };
      }
      case "interchange_import": {
        window.__lastInterchangeImport = {
          format: args.format,
          src: args.src,
          spec: args.spec,
        };
        return { bookId: "the-wake", created: 2, rels: ["books/the-wake/content/aaaaaaaaaaaaa.nwd"] };
      }
      case "universe_settings_get":
        return spellSettings();
      case "universe_settings_set": {
        const incoming = args.settings ?? {};
        if (incoming.generateStubNotes != null) {
          spell.generateStubNotes = incoming.generateStubNotes;
        }
        if (incoming.commitChats != null) {
          spell.commitChats = incoming.commitChats;
        }
        if (incoming.spellEnabled != null) {
          spell.spellEnabled = incoming.spellEnabled;
        }
        if (incoming.spellDialect != null) {
          spell.spellDialect = incoming.spellDialect;
        }
        if (incoming.spellWords != null) {
          spell.spellWords = incoming.spellWords.slice();
        }
        return spellSettings();
      }
      case "spell_add_word": {
        const word = String(args.word ?? "").trim();
        if (!word || /\s/.test(word)) {
          throw { code: "invalid-spell-word", message: "not a dictionary word" };
        }
        if (!spell.spellWords.some((existing) => existing.toLowerCase() === word.toLowerCase())) {
          spell.spellWords.push(word);
        }
        return spellSettings();
      }
      case "spell_remove_word": {
        const word = String(args.word ?? "").trim().toLowerCase();
        spell.spellWords = spell.spellWords.filter((existing) => existing.toLowerCase() !== word);
        return spellSettings();
      }
      case "spell_lint": {
        if (!spell.spellEnabled) {
          return [];
        }
        const text = String(args.text ?? "");
        const known = new Set(spell.spellWords.map((word) => word.toLowerCase()));
        for (const extra of args.extraWords ?? []) {
          known.add(String(extra).toLowerCase());
        }
        const from = text.indexOf("teh");
        if (from < 0 || known.has("teh")) {
          return [];
        }
        return [{ from, to: from + 3, word: "teh", suggestions: ["the"] }];
      }
      default:
        if (String(cmd).startsWith("plugin:webview") || String(cmd).startsWith("plugin:window")) {
          throw { code: "unsupported", message: "no native window in mock" };
        }
        // Fail closed: a spec must never pass over a command the mock fakes as null.
        window.__aaUnhandled.push(String(cmd));
        // Reported to the test process too (e2e/fixtures.ts); survives reloads.
        void window.__aaReportUnhandled?.(String(cmd));
        throw { code: "mock-unhandled", message: `mock-tauri has no handler for ${cmd}` };
    }
  }
}
