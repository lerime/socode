// SOCode 0.1.28's feature tour: one draw function per step of `tour.steps`
// in 0.1.28.md. Each returns the shapes of an 800×450 stage `t` seconds after
// the step opened. It draws no pictures, so there are none to upload, and the
// scenes take the colors of the user's theme (whats-new/README.md, "Feature
// tour"). Names and numbers in them are made up.

const clamp = x => Math.max(0, Math.min(1, x));
// How far `t` is between `a` and `b`, 0–1.
const seg = (t, a, b) => clamp((t - a) / (b - a));
const ease = x => 1 - Math.pow(1 - x, 3);
const glide = x => x * x * (3 - 2 * x);
const mix = (a, b, x) => a + (b - a) * x;
// 1 between `a` and `b`, fading in and out over `f` seconds.
const during = (t, a, b, f = .25) => seg(t, a, a + f) * (1 - seg(t, b - f, b));
// The part of `value` typed so far.
const typed = (value, t, start, each = .09) => value.slice(0, Math.max(0, Math.floor((t - start) / each)));

const box = (x, y, w, h, color, opacity, radius = 0) => opacity <= 0 || w <= 0 || h <= 0 ? [] : [
  visual.rect(x, y, w, h, {color, opacity: Math.min(1, opacity), radius}),
];
const edge = (x, y, w, h, opacity, radius = 0, color = 'ink', stroke = 1) => opacity <= 0 ? [] : [
  visual.rect(x, y, w, h, {color, stroke, opacity: Math.min(1, opacity), radius}),
];
const rule = (x1, y1, x2, y2, on) => on <= 0 ? [] : [visual.line(x1, y1, x2, y2, {width: 1, color: 'ink', opacity: .12 * on})];
const text = (x, y, value, on, o = {}) => on <= 0 || value === '' ? [] : [
  visual.label(x, y, value, {size: o.size ?? 12, color: o.color ?? 'ink', weight: o.weight ?? 'regular',
    align: o.align ?? 'left', opacity: Math.min(1, on)}),
];
const quiet = (x, y, value, on, o = {}) => text(x, y, value, on, {color: 'muted', size: 11, ...o});
// A solid pane with a hairline around it.
const pane = (x, y, w, h, on, radius = 12, tint = .045) => [
  ...box(x, y, w, h, 'surface', on, radius), ...box(x, y, w, h, 'ink', tint * on, radius), ...edge(x, y, w, h, .15 * on, radius),
];
// Something in front of the scene, with a soft shade under it.
const sheet = (x, y, w, h, on, radius = 12) => [
  ...[10, 6, 3].flatMap(d => box(x - d, y - d + 5, w + 2 * d, h + 2 * d, 'surface', .3 * on, radius + d)),
  ...pane(x, y, w, h, on, radius, .085),
];
const ring = (x, y, w, h, on, color = 'accent', radius = 8) => [
  ...box(x, y, w, h, color, .1 * on, radius), ...edge(x, y, w, h, on, radius, color, 1.5),
];
// A click at x, y: a ring that grows and fades.
const pulse = (x, y, t, start, color = 'accent') => {
  const p = seg(t, start, start + .6);
  return p <= 0 || p >= 1 ? [] : [
    visual.circle(x, y, 6 + 20 * ease(p), {color, stroke: 2.5, opacity: 1 - p}),
    visual.circle(x, y, 6, {color, opacity: .8 * (1 - p)}),
  ];
};
// The heading of a scene, with a short line under it.
const say = (title, line, on) => on <= 0 ? [] : [
  ...text(400, 20 + 8 * (1 - ease(on)), title, on, {size: 21, weight: 'bold', align: 'center'}),
  ...text(400, 52 + 8 * (1 - ease(on)), line, on, {size: 14, color: 'muted', align: 'center'}),
];
// Soft light behind a scene: stacked translucent circles that drift.
const glow = (cx, cy, r, color, t) => [1, .82, .64, .46, .28].map(k =>
  visual.circle(cx + 10 * Math.sin(t * .6), cy + 8 * Math.cos(t * .5), r * k, {color, opacity: .03}));
const chip = (x, y, w, value, on, active) => [
  ...box(x, y, w, 24, 'ink', (active ? .14 : .05) * on, 7),
  ...text(x + 12, y + 5, value, on, {size: 11.5, color: active ? 'ink' : 'muted', weight: active ? 'medium' : 'regular'}),
];
const bars = (x, y, widths, on, gap = 14, color = 'ink') => widths.flatMap((w, i) => box(x, y + i * gap, w, 6, color, .16 * on, 3));

// 1. A link opens beside the chat; the tools and the Activity Panel share
// that place.
const beside = t => {
  const out = [...glow(200, 260, 250, 'accent', t), ...glow(620, 250, 240, 'series3', t)];
  const on = ease(seg(t, 0, .5)), x = 40, y = 92 + 18 * (1 - on), w = 720, h = 340;
  out.push(...pane(x, y, w, h, on));
  const open = glide(seg(t, 1.9, 2.5)), split = mix(w, 372, open), cw = split - 40;
  out.push(...chip(x + 12, y + 9, 176, 'Group alerts by source', on, true), ...rule(x, y + 42, x + w, y + 42, on));
  // The chat.
  const asked = ease(seg(t, .3, .7)), bw = 216;
  out.push(...box(x + split - 20 - bw, y + 58, bw, 28, 'ink', .1 * asked, 14));
  out.push(...text(x + split - 20 - bw / 2, y + 65, 'Group the alerts by source', asked, {align: 'center'}));
  const said = seg(t, .8, 1.1);
  out.push(...text(x + 20, y + 106, 'Done. Alerts are grouped by source now.', said));
  out.push(...text(x + 20, y + 128, 'Preview:', said), ...text(x + 72, y + 128, 'localhost:3000/alerts', said, {color: 'accent', weight: 'medium'}));
  out.push(...pulse(x + 130, y + 136, t, 1.45));
  out.push(...edge(x + 20, y + h - 64, cw, 46, .2 * on, 11), ...quiet(x + 34, y + h - 49, 'Ask, build, or describe a change…', on, {size: 12}));
  if (open <= 0) return [...out, ...say('Open it beside the chat', 'A link, a file or a tool, without losing your place.', seg(t, .1, .4))];
  // The panel at its right edge.
  const px = x + split, pw = w - split, inner = seg(t, 2.3, 2.6);
  out.push(...rule(px, y + 42, px, y + h, open));
  const activity = seg(t, 6.3, 6.55), side = 1 - activity, diff = seg(t, 4.3, 4.5);
  out.push(...chip(px + 12, y + 50, 108, 'Sample alerts', inner * side, diff < .5));
  out.push(...chip(px + 126, y + 50, 82, 'Changes', seg(t, 4.1, 4.3) * side, diff >= .5));
  // A page.
  const page = inner * (1 - diff) * side;
  out.push(...text(px + 20, y + 92, 'Alerts', page, {size: 16, weight: 'semibold'}));
  [['Billing', 'negative', .82], ['Webhooks', 'warning', .55], ['Sign-in', 'positive', .3]].forEach(([name, color, share], i) => {
    const row = page * seg(t, 2.5 + i * .12, 2.8 + i * .12), ry = y + 126 + i * 54;
    out.push(...box(px + 18, ry, pw - 36, 44, 'ink', .05 * row, 9), ...text(px + 30, ry + 7, name, row, {weight: 'medium'}));
    out.push(...box(px + 30, ry + 29, pw - 60, 5, 'ink', .1 * row, 3), ...box(px + 30, ry + 29, (pw - 60) * share * ease(seg(t, 2.6, 3.4)), 5, color, .9 * row, 3));
  });
  // Changes.
  const code = diff * side;
  out.push(...text(px + 20, y + 90, 'src/alerts.ts', code, {weight: 'medium'}), ...text(px + pw - 20, y + 90, '+3  −1', code, {color: 'positive', align: 'right', size: 11}));
  [[210, null], [168, 'negative'], [232, 'positive'], [196, 'positive'], [140, 'positive'], [220, null], [120, null]].forEach(([len, color], i) => {
    const ry = y + 114 + i * 24;
    if (color) out.push(...box(px + 1, ry, pw - 2, 24, color, .16 * code));
    out.push(...box(px + 34, ry + 9, len, 6, color ?? 'ink', (color ? .75 : .2) * code, 3));
  });
  // The Activity Panel.
  const rows = [['Environment', null], ['feature/alerts-by-source', 'accent'], ['Agent memory', 'series3'], ['Outputs', null], ['Sample alerts by source', 'series4'], ['Changes', null], ['#128  Group alerts by source', 'positive']];
  let ry = y + 56;
  rows.forEach(([name, color], i) => {
    const show = activity * seg(t, 6.4 + i * .06, 6.65 + i * .06);
    if (!color) { ry += i ? 8 : 0; out.push(...quiet(px + 20, ry, name, show)); ry += 24; return; }
    out.push(...(show > 0 ? [visual.circle(px + 26, ry + 8, 4, {color, opacity: show})] : []), ...text(px + 42, ry, name, show)); ry += 27;
  });
  const button = activity * seg(t, 6.9, 7.1);
  out.push(...box(px + 42, ry + 2, 62, 24, 'ink', .12 * button, 7), ...text(px + 73, ry + 7, 'Merge', button, {size: 11.5, weight: 'medium', align: 'center'}));
  out.push(...say('Open it beside the chat', 'A link, a file or a tool, without losing your place.', 1 - seg(t, 3.9, 4.1)));
  out.push(...say('Tools are tabs there', 'Changes, Explorer, the browser, the emulator…', during(t, 4.1, 6.3)));
  out.push(...say('Or see what the chat works with', 'Its branch, outputs and pull requests.', seg(t, 6.35, 6.6)));
  return out;
};

// 2. The repository's log: filtered, then a commit and a file's diff.
const COMMITS = [
  ['Retry failed deliveries', 'Ada', 'Today', 0], ['Show the sign-in error', 'Lin', 'Today', 1],
  ['Merge branch alerts', 'Ada', 'Dec 30', 0], ['Sort alerts by source', 'Sam', 'Dec 30', 1],
  ['Retry on a lost connection', 'Ada', 'Dec 29', 0], ['Release 2.4', 'Lin', 'Dec 28', 0],
  ['Faster first page', 'Sam', 'Dec 28', 0], ['Limit each retry to 30 s', 'Ada', 'Dec 27', 0],
];
const git = t => {
  const out = [...glow(230, 260, 260, 'series3', t), ...glow(620, 260, 230, 'positive', t)];
  const on = ease(seg(t, 0, .5)), x = 40, y = 92 + 18 * (1 - on), w = 720, h = 340, a = x + 164, b = x + 498;
  out.push(...pane(x, y, w, h, on), ...rule(a, y, a, y + h, on), ...rule(b, y, b, y + h, on));
  // Branches and tags.
  [['HEAD', 0], ['Local', 1], ['main', 2], ['alerts', 2], ['Remote', 1], ['origin/main', 2], ['origin/alerts', 2], ['Tags', 1], ['v2.4', 2]].forEach(([name, kind], i) => {
    const row = on * seg(t, .2 + i * .04, .45 + i * .04), ry = y + 14 + i * 27;
    if (kind === 0) out.push(...box(x + 8, ry - 5, 148, 25, 'ink', .1 * row, 7));
    out.push(...text(x + (kind === 2 ? 32 : 18), ry, name, row, {color: kind === 1 ? 'muted' : 'ink', size: kind === 1 ? 11 : 12, weight: kind ? 'regular' : 'medium'}));
  });
  // The filter.
  const word = typed('retry', t, 2.2, .12), active = during(t, 1.9, 4.2);
  out.push(...box(a + 12, y + 10, 148, 26, 'ink', .07 * on, 7), ...edge(a + 12, y + 10, 148, 26, active, 7, 'accent', 1.5));
  out.push(...(word ? text(a + 22, y + 16, word, on) : quiet(a + 22, y + 16, 'Text or hash', on, {size: 12})));
  out.push(...quiet(a + 178, y + 17, 'User', on), ...quiet(a + 226, y + 17, 'Date', on), ...quiet(a + 274, y + 17, 'Paths', on), ...rule(a, y + 46, b, y + 46, on));
  // Commits; those the filter keeps move up.
  const f = glide(seg(t, 2.9, 3.4)), lane = k => a + 20 + k * 12, matches = COMMITS.map(c => /retry/i.test(c[0]));
  const at = COMMITS.map((_, i) => y + 60 + mix(i, matches.slice(0, i).filter(Boolean).length, matches[i] ? f : 0) * 33);
  const graph = on * (1 - f);
  if (graph > 0) {
    out.push(visual.line(lane(0), at[0] + 8, lane(0), y + 60 + 7 * 33 + 8, {width: 2, color: 'accent', opacity: .7 * graph}));
    out.push(visual.polyline([[lane(0), y + 68], [lane(1), y + 93], [lane(1), y + 110], [lane(0), y + 134]], {width: 2, color: 'series3', opacity: .7 * graph}));
    out.push(visual.polyline([[lane(0), y + 134], [lane(1), y + 159], [lane(1), y + 176], [lane(0), y + 200]], {width: 2, color: 'series3', opacity: .7 * graph}));
  }
  const picked = seg(t, 4.7, 4.9);
  out.push(...box(a + 6, at[0] - 6, b - a - 12, 28, 'accent', .2 * picked, 7));
  COMMITS.forEach(([name, who, when, k], i) => {
    const row = on * seg(t, .3 + i * .05, .6 + i * .05) * (matches[i] ? 1 : 1 - seg(f, 0, .5));
    if (row <= 0) return;
    out.push(visual.circle(mix(lane(k), lane(0), f), at[i] + 8, 4.5, {color: k ? 'series3' : 'accent', opacity: row}));
    out.push(...text(a + 48, at[i], name, row), ...quiet(b - 62, at[i] + 1, who, row, {align: 'right'}), ...quiet(b - 12, at[i] + 1, when, row, {align: 'right'}));
  });
  out.push(...pulse(a + 130, at[0] + 8, t, 4.35));
  // The commit.
  out.push(...quiet((b + x + w) / 2, y + 150, 'Select a commit', on * (1 - picked), {align: 'center'}));
  const show = seg(t, 4.85, 5.15);
  out.push(...quiet(b + 16, y + 14, '3 files', show));
  [['deliver.rs', '+42'], ['queue.rs', '+8'], ['deliver_test.rs', '+31']].forEach(([name, count], i) => {
    const ry = y + 40 + i * 27;
    if (i === 0) out.push(...box(b + 8, ry - 6, x + w - b - 16, 26, 'ink', .1 * seg(t, 6.2, 6.4), 7));
    out.push(...text(b + 16, ry, name, show, {color: 'accent'}), ...text(x + w - 16, ry, count, show, {color: 'positive', align: 'right', size: 11}));
  });
  out.push(...rule(b, y + 128, x + w, y + 128, show), ...text(b + 16, y + 142, 'Retry failed deliveries', show, {weight: 'semibold'}));
  out.push(...bars(b + 16, y + 170, [180, 158, 172, 96], show), ...quiet(b + 16, y + 238, '7b410cd  Ada, today', show));
  out.push(...pulse(b + 50, y + 48, t, 5.95));
  // The file's diff, over the log.
  const d = ease(seg(t, 6.5, 6.9)), dx = x + 60, dy = y + 62 + 20 * (1 - d), dw = 420;
  out.push(...sheet(dx, dy, dw, 226, d), ...text(dx + 18, dy + 13, 'deliver.rs', d, {weight: 'semibold'}), ...quiet(dx + dw - 18, dy + 14, '7b410cd', d, {align: 'right'}), ...rule(dx, dy + 40, dx + dw, dy + 40, d));
  [[250, null], [214, 'negative'], [280, 'positive'], [236, 'positive'], [300, 'positive'], [180, null], [226, null]].forEach(([len, color], i) => {
    const ry = dy + 48 + i * 24;
    if (color) out.push(...box(dx + 1, ry, dw - 2, 24, color, .17 * d));
    out.push(...quiet(dx + 18, ry + 5, String(118 + i), d), ...box(dx + 58, ry + 9, len, 6, color ?? 'ink', (color ? .8 : .22) * d, 3));
  });
  out.push(...say('The whole repository’s history', 'Every branch and tag, one click from the footer.', during(t, .1, 2)));
  out.push(...say('Find the commit you mean', 'Filter by text, hash, user, date or path.', during(t, 2.05, 4.5)));
  out.push(...say('Then read what it changed', 'Click a file to see its diff in that commit.', seg(t, 4.6, 4.85)));
  return out;
};

// 3. The gauge opens the Context window; a lower limit makes it fuller.
const PARTS = [['Messages', 'accent', 318, '318K'], ['System tools', 'series4', 16, '16K'], ['Memory files', 'positive', 13, '13K'], ['Skills', 'warning', 11, '11K'], ['MCP tools', 'series3', 7, '7K']];
const context = t => {
  const out = [...glow(250, 270, 250, 'warning', t), ...glow(560, 240, 250, 'accent', t)];
  const on = ease(seg(t, 0, .5)), x = 40, y = 92 + 18 * (1 - on), w = 720, h = 340;
  out.push(...pane(x, y, w, h, on));
  out.push(...bars(x + 28, y + 34, [250, 214, 236, 120], on, 17), ...box(x + 28, y + 122, 190, 60, 'ink', .05 * on, 9), ...bars(x + 42, y + 138, [130, 96], on, 17));
  out.push(...edge(x + 20, y + h - 88, w - 40, 46, .2 * on, 11), ...quiet(x + 34, y + h - 73, 'Ask, build, or describe a change…', on, {size: 12}));
  // 365K of 1M, then of 400K.
  const change = glide(seg(t, 5.2, 5.9)), limit = mix(1000, 400, change), used = 365 / limit, full = seg(t, 5.4, 5.8);
  const gx = x + w - 138, gy = y + h - 33, tone = full > .5 ? 'negative' : 'muted';
  out.push(...box(gx, gy, 118, 24, tone, .14 * on, 12), ...edge(gx, gy, 118, 24, .5 * on * full, 12, tone), ...box(gx + 12, gy + 9, 58, 6, 'ink', .16 * on, 3), ...box(gx + 12, gy + 9, 58 * used, 6, tone, on, 3));
  out.push(...text(gx + 106, gy + 5, `${Math.round(used * 100)}%`, on, {size: 11.5, weight: 'semibold', color: tone, align: 'right'}));
  out.push(...ring(gx - 3, gy - 3, 124, 30, during(t, .8, 1.7), 'accent', 15), ...pulse(gx + 59, gy + 12, t, 1.3));
  // The window.
  const open = ease(seg(t, 1.7, 2.05)), cx = 400, cw = 340, cy = 100 + 14 * (1 - open), inner = cw - 36, l = cx + 18, r = cx + cw - 18;
  out.push(...sheet(cx, cy, cw, 288, open));
  out.push(...text(l, cy + 14, 'Context', open, {size: 14, weight: 'semibold'}), ...text(l, cy + 42, `${Math.round(used * 100)}% used`, open, {weight: 'medium'}), ...quiet(r, cy + 43, `365K / ${limit > 999 ? '1M' : `${Math.round(limit)}K`}`, open, {align: 'right'}));
  out.push(...box(l, cy + 66, inner, 8, 'ink', .13 * open, 4));
  let from = l;
  const grow = ease(seg(t, 1.95, 2.7));
  PARTS.forEach(([, color, size]) => { const width = inner * size / limit * grow; out.push(...box(from, cy + 66, Math.max(0, width - 1), 8, color, open, 2)); from += width; });
  out.push(...text(l, cy + 92, 'Auto-compact at', open), ...box(r - 66, cy + 86, 66, 26, 'ink', .1 * open, 7), ...text(r - 33, cy + 92, t > 5.2 ? '400K' : 'Auto', open, {weight: 'medium', align: 'center'}));
  PARTS.forEach(([name, color, size, count], i) => {
    const row = open * seg(t, 2.1 + i * .08, 2.35 + i * .08), ry = cy + 124 + i * 22;
    out.push(...box(l, ry + 3, 9, 9, color, row, 2), ...text(l + 20, ry, name, row), ...quiet(r - 58, ry + 1, count, row, {align: 'right'}), ...text(r, ry, `${(size / limit * 100).toFixed(1)}%`, row, {size: 11.5, align: 'right'}));
  });
  out.push(...rule(cx, cy + 240, cx + cw, cy + 240, open), ...quiet(l, cy + 257, full > .5 ? '2K until auto-compact' : 'Room to spare', open));
  out.push(...box(r - 122, cy + 250, 122, 28, 'ink', .13 * open, 7), ...text(r - 61, cy + 257, 'Compact session', open, {weight: 'medium', align: 'center'}));
  out.push(...pulse(r - 33, cy + 99, t, 3.6));
  // The sizes.
  const menu = seg(t, 3.9, 4.1) * (1 - seg(t, 5.15, 5.3)), mx = r - 150, my = cy + 118;
  out.push(...sheet(mx, my, 150, 130, menu, 10));
  ['Auto', '1M', '500K', '400K'].forEach((name, i) => {
    const hot = i === 3 ? seg(t, 4.3, 4.5) : 0;
    out.push(...box(mx + 6, my + 6 + i * 30, 138, 28, 'ink', .14 * hot * menu, 7), ...text(mx + 18, my + 13 + i * 30, name, menu, {weight: 'medium'}));
  });
  out.push(...pulse(mx + 40, my + 110, t, 4.7), ...ring(r - 126, cy + 246, 130, 36, seg(t, 7.2, 7.5), 'accent', 10));
  out.push(...say('How full is this chat?', 'Click the gauge under the message box.', during(t, .1, 1.8)));
  out.push(...say('See what fills it', 'Messages, tools, memory files and skills.', during(t, 1.85, 3.8)));
  out.push(...say('Choose when it is compacted', 'For this chat only. The gauge follows your limit.', during(t, 3.85, 7.1)));
  out.push(...say('Or compact it yourself', 'Any time, from the same window.', seg(t, 7.15, 7.4)));
  return out;
};

// 4. An artifact stays readable once its file is gone, with its versions.
const ENTRIES = [['Sample alerts by source', 'This chat · 3 versions', 'accent'], ['Release notes', 'This chat · today', 'series3'], ['Queue depth by hour', 'Plan the on-call week · 3d', 'series4'], ['Weekly review', 'Ada · 4d', 'positive']];
const artifacts = t => {
  const out = [...glow(210, 250, 250, 'series4', t), ...glow(610, 260, 250, 'accent', t)];
  const on = ease(seg(t, 0, .5)), x = 40, y = 92 + 18 * (1 - on), h = 340, w = 282;
  out.push(...pane(x, y, w, h, on), ...text(x + 18, y + 14, 'Artifacts', on, {size: 14, weight: 'semibold'}));
  out.push(...box(x + 14, y + 42, w - 28, 28, 'ink', .06 * on, 8), ...quiet(x + 26, y + 49, 'Search artifacts', on, {size: 12}));
  const picked = seg(t, 2.6, 2.8);
  ENTRIES.forEach(([name, line, color], i) => {
    const p = seg(t, .4 + i * .14, .8 + i * .14), ry = y + 84 + i * 58 + 12 * (1 - ease(p));
    if (i === 0) out.push(...box(x + 8, ry - 6, w - 16, 52, 'accent', .16 * picked, 9));
    out.push(...box(x + 18, ry + 3, 32, 32, color, .2 * p, 8), ...box(x + 27, ry + 12, 14, 3, color, p, 1.5), ...box(x + 27, ry + 18, 14, 3, color, p, 1.5), ...box(x + 27, ry + 24, 9, 3, color, p, 1.5));
    out.push(...text(x + 62, ry + 1, name, p, {weight: 'medium'}), ...quiet(x + 62, ry + 20, line, p));
  });
  // Its file is deleted.
  const file = during(t, .9, 2.35), fx = 470, fy = 206;
  out.push(...pane(fx, fy, 200, 58, file, 12), ...text(fx + 100, fy + 13, 'alerts.html', file, {size: 13, weight: 'medium', align: 'center'}), ...quiet(fx + 100, fy + 33, seg(t, 1.5, 1.6) > 0 ? 'Deleted from the project' : 'In the project', file, {align: 'center', color: t > 1.5 ? 'negative' : 'muted'}));
  const strike = ease(seg(t, 1.45, 1.75));
  if (strike > 0 && file > 0) out.push(visual.line(fx + 62, fy + 22, fx + 62 + 76 * strike, fy + 22, {width: 1.5, color: 'negative', opacity: file}));
  out.push(...pulse(x + 120, y + 104, t, 2.4));
  // The copy.
  const open = ease(seg(t, 2.85, 3.3)), ax = 344 + 40 * (1 - open), aw = 416;
  out.push(...pane(ax, y, aw, h, open), ...chip(ax + 12, y + 9, 176, 'Sample alerts by source', open, true), ...rule(ax, y + 42, ax + aw, y + 42, open));
  const old = seg(t, 6.1, 6.4), vx = ax + aw - 150;
  out.push(...box(vx, y + 9, 78, 24, 'ink', .1 * open, 7), ...text(vx + 39, y + 14, old > .5 ? 'Version 2' : 'Version 3', open, {size: 11.5, align: 'center'}), ...text(ax + aw - 34, y + 14, 'Share', open, {size: 11.5, align: 'center'}));
  out.push(...text(ax + 24, y + 60, 'Alerts by source', open, {size: 17, weight: 'bold'}), ...quiet(ax + 24, y + 86, old > .5 ? 'First three sources' : 'Last seven days', open, {size: 12}));
  const base = y + 296;
  [['Billing', .92, .7], ['Webhooks', .66, .82], ['Sign-in', .48, .4], ['Search', .34, 0], ['Email', .22, 0]].forEach(([name, now, before], i) => {
    const tall = 168 * mix(now, before, glide(old)) * ease(seg(t, 3.1 + i * .08, 3.8 + i * .08)), bx = ax + 32 + i * 74;
    const there = before ? 1 : 1 - old;
    out.push(...box(bx, base - tall, 50, tall, ['accent', 'series3', 'series4', 'positive', 'warning'][i], .85 * open * there, 5), ...quiet(bx + 25, base + 10, name, open * there, {align: 'center'}));
  });
  out.push(...rule(ax + 24, base, ax + aw - 24, base, open));
  out.push(...pulse(vx + 39, y + 21, t, 4.6));
  const menu = seg(t, 4.9, 5.1) * (1 - seg(t, 6, 6.15)), my = y + 40;
  out.push(...sheet(vx - 60, my, 168, 100, menu, 10));
  ['Version 3', 'Version 2', 'Version 1'].forEach((name, i) => {
    out.push(...box(vx - 54, my + 6 + i * 30, 156, 28, 'ink', .14 * menu * (i === 1 ? seg(t, 5.2, 5.4) : 0), 7), ...text(vx - 42, my + 13 + i * 30, name, menu), ...quiet(vx + 92, my + 14 + i * 30, ['now', '1h', '2h'][i], menu, {align: 'right'}));
  });
  out.push(...pulse(vx - 10, my + 50, t, 5.55));
  out.push(...say('Every artifact, in one place', 'SOCode keeps a copy of what your chats publish.', during(t, .1, 2.7)));
  out.push(...say('Readable when its file is gone', 'It opens in a tab, right in the app.', during(t, 2.75, 4.7)));
  out.push(...say('Go back to an earlier version', 'Or share it from the same bar.', seg(t, 4.75, 5)));
  return out;
};

// 5. A file mask narrows the search to the files it names.
const HITS = [['deliver.rs', 'fn retry(job: Job) {'], ['app.js', 'const retry = 3;'], ['README.md', 'How to retry a delivery'], ['queue.rs', 'retry_after: Duration,'], ['nextjs/config.json', '"retry": true'], ['worker.rs', 'self.retry(job).await']];
const mask = t => {
  const out = [...glow(260, 250, 260, 'positive', t), ...glow(570, 260, 250, 'accent', t)];
  const on = ease(seg(t, 0, .5)), x = 90, y = 92 + 18 * (1 - on), w = 620, h = 340;
  out.push(...pane(x, y, w, h, on), ...text(x + 22, y + 16, typed('retry', t, .5, .1), on, {size: 16, weight: 'medium'}));
  if (t < .6) out.push(...quiet(x + 22, y + 17, 'Search', on, {size: 15}));
  out.push(...rule(x, y + 50, x + w, y + 50, on));
  ['All', 'Files', 'Content'].forEach((name, i) => out.push(...chip(x + 16 + i * 62, y + 59, i === 2 ? 70 : 56, name, on, i === 2)));
  // The mask's checkbox and field.
  const value = typed('*.rs', t, 2.7, .16), ticked = seg(t, 2.8, 3), fx = x + w - 176;
  out.push(...quiet(fx - 96, y + 65, 'File mask', on, {size: 12, color: ticked > .5 ? 'ink' : 'muted'}), ...edge(fx - 118, y + 64, 14, 14, .4 * on, 4), ...box(fx - 118, y + 64, 14, 14, 'accent', ticked * on, 4));
  if (ticked > 0) out.push(visual.polyline([[fx - 115, y + 71], [fx - 112, y + 74], [fx - 107, y + 68]], {width: 1.8, color: 'surface', opacity: ticked}));
  out.push(...box(fx - 30, y + 58, 190, 26, 'ink', .07 * on, 7), ...edge(fx - 30, y + 58, 190, 26, seg(t, 2.2, 2.4), 7, 'accent', 1.5));
  out.push(...(value ? text(fx - 18, y + 64, value, on, {weight: 'medium'}) : quiet(fx - 18, y + 65, '*.js, *.ts', on, {size: 12})), ...pulse(fx + 30, y + 71, t, 1.95));
  out.push(...rule(x, y + 94, x + w, y + 94, on));
  const f = glide(seg(t, 3.5, 4)), keep = HITS.map(([name]) => name.endsWith('.rs'));
  HITS.forEach(([name, line], i) => {
    const row = seg(t, 1 + i * .06, 1.25 + i * .06) * (keep[i] ? 1 : 1 - seg(f, 0, .5));
    const ry = y + 106 + mix(i, keep.slice(0, i).filter(Boolean).length, keep[i] ? f : 0) * 38;
    if (keep[i]) out.push(...box(x + 10, ry - 5, w - 20, 32, 'positive', .1 * f * row, 8));
    out.push(...text(x + 24, ry + 2, line, row, {size: 12.5}), ...quiet(x + w - 24, ry + 3, name, row, {align: 'right', size: 12, color: keep[i] && f > .5 ? 'positive' : 'muted'}));
  });
  const count = seg(t, 4.1, 4.4);
  out.push(...quiet(x + w / 2, y + h - 26, '3 matches in 3 files', count, {align: 'center', size: 12}));
  out.push(...say('Too many matches?', 'Search a project’s content with ⌘⇧F.', during(t, .1, 2.2)));
  out.push(...say('Name the files you mean', 'Type a mask, or pick languages from its list.', during(t, 2.25, 4.1)));
  out.push(...say('Only those are searched', 'Untick the box to see every file again.', seg(t, 4.15, 4.4)));
  return out;
};

const STEPS = [beside, git, context, artifacts, mask];

return (t, step) => visual.canvas(STEPS[step](t), {width: 800, height: 450});
