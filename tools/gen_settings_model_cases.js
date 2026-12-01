// Makes tests/fixtures/settings_model.json: what the settings page's own JavaScript (wallpaper/settings.html) answers
// for a long list of cases. renderer/src/settingsmodel.rs has to answer the same. The page's real code is cut out of
// the HTML and run here with the browser parts (the readout, sounds, timers) replaced by recorders.
//   node tools/gen_settings_model_cases.js
const fs = require('fs'), vm = require('vm'), path = require('path');
const root = path.join(__dirname, '..');
const html = fs.readFileSync(path.join(root, 'wallpaper', 'settings.html'), 'utf8');
const reply = JSON.parse(fs.readFileSync(path.join(root, 'tests', 'fixtures', 'settings_reply.json'), 'utf8'));

const between = (a, b) => { const i = html.indexOf(a), j = html.indexOf(b, i); if (i < 0 || j < 0) throw new Error('marker ' + a + ' / ' + b); return html.slice(i, j); };
const code = [
  between('const KNOBS', '// ---------- talking to the feed'),
  between('function set(k, v, now)', 'async function flush'),
  between('const SOUND_OF', 'function toggleSound'),
  between('function resetGroup', '{ const c = document.querySelector'),
  between('const activeBg', '// the window wears the theme'),
].join('\n');

// ---- the stand-ins
const ctx = { window: {}, console, JSON, Object, Array, String, Math };
vm.createContext(ctx);
vm.runInContext(fs.readFileSync(path.join(root, 'wallpaper', 'looks.js'), 'utf8'), ctx);
vm.runInContext(`
var muted = false, armed = false, said = null, sounds = [], timerCalls = 0, timerDelay = null;
var elements = {};
function mkEl() { return { textContent: '', className: '', innerHTML: '', hidden: false, children: [], style: { setProperty() {} }, scrollHeight: 0,
  classList: { remove() {}, add() {} }, appendChild(c) { this.children.push(c); } }; }
function $(id) { if (!elements[id]) { elements[id] = mkEl(); if (id === 'readout') elements[id].children = [mkEl(), mkEl()]; } return elements[id]; }
function render() {}
function flush() {}
function knob() { return mkEl(); }
function snd(k) { if (!muted) sounds.push(k); }
var setTimeout = (f, ms) => { timerCalls++; timerDelay = ms; return timerCalls; };
var clearTimeout = () => {};
`, ctx);
vm.runInContext(code + `
var __api = { get S() { return S; }, set S(v) { S = v; }, get C() { return C; }, set C(v) { C = v; }, set D(v) { D = v; },
  get pending() { return pending; }, set pending(v) { pending = v; }, get cleared() { return cleared; }, set cleared(v) { cleared = v; },
  get focusHelp() { return focusHelp; }, set focusHelp(v) { focusHelp = v; }, set optsFor(v) { optsFor = v; }, get GROUPS() { return GROUPS; },
  get GROUP_HELP() { return GROUP_HELP; }, get KNOB_HELP() { return KNOB_HELP; } };
`, ctx);
const P = ctx.__api;
const run = s => vm.runInContext(s, ctx);
const copy = o => JSON.parse(JSON.stringify(o));
const LOOKS = ctx.window.LOOKS;

const C0 = { ...copy(reply.choices), ranges: reply.ranges, options: reply.options, themeRain: reply.theme_rain };
const fresh = (set = {}, flags = {}) => {
  P.C = copy(C0); P.D = copy(reply.defaults);
  // options come and go with the background; the page keeps every name it has drawn
  // (the port does the same: default theme's background first, then the case's)
  P.S = copy(reply.settings);
  P.optsFor = null; P.GROUPS.options = [];
  for (const k of Object.keys(P.KNOB_HELP)) if (/_/.test(k)) delete P.KNOB_HELP[k];
  run('elements = {}; renderOpts()');
  P.S = { ...copy(reply.settings), ...copy(set) };
  P.pending = {}; P.cleared = !!flags.cleared; P.focusHelp = flags.focus || null;
  run(`armed = ${!!flags.armed}; muted = ${!!flags.muted}; said = null; sounds = []; timerCalls = 0; timerDelay = null;`);
  run('renderOpts()');
};
const readout = () => {
  const [a, b] = run(`$('readout').children`);
  const fam = b.style.fontFamily;
  let face = null;
  if (fam) for (const [k, f] of Object.entries(LOOKS.fonts || {})) if (f && f.family === fam) { face = k; break; }
  return { l1: a.textContent, l2: b.textContent, bad: / err/.test(b.className), face };
};
const flagsOf = c => { const o = {}; if (c.set && Object.keys(c.set).length) o.set = c.set; for (const f of ['cleared', 'armed', 'muted']) if (c[f]) o[f] = true; return o; };

const out = { words: [], help: [], sets: [], groups: [], opts: [] };
const choices = reply.choices, themes = Object.keys(choices.theme);
const stateVariants = [];
for (const t of themes) stateVariants.push({ set: { theme: t } });
stateVariants.push({ set: {} }, { set: { palette: 'matrix' } }, { set: { font: Object.keys(choices.font)[3] } },
  { set: {}, cleared: true }, { set: {}, armed: true }, { set: {}, muted: true }, { set: { paused: true } });

// ---- words: optName and optText for every option of every kind, under several themes
for (const kind of ['theme', 'mode', 'masked', 'corner', 'palette', 'rain', 'font', 'transition']) {
  const vals = Object.keys(choices[kind] || {}).concat(['theme']);
  for (const v of vals) for (const sv of [{ set: {} }, { set: { theme: 'drafting' } }, { set: { theme: themes[themes.length - 1] } }]) {
    if (kind === 'theme' && v === 'theme') continue;
    fresh(sv.set);
    let name = null, text = null;
    try { name = run(`optName(${JSON.stringify(kind)}, ${JSON.stringify(v)})`); } catch {}
    try { text = run(`optText(${JSON.stringify(kind)}, ${JSON.stringify(v)})`); } catch {}
    if (name === null) continue;
    out.words.push({ kind, v, ...flagsOf(sv), name, text });
  }
}
for (const [k, ks] of Object.entries(reply.options)) for (const key of ks) for (const kind of [key]) {
  fresh({ rain: k });
  const row = { kind, v: 'x', set: { rain: k } };
  try { row.name = run(`optName(${JSON.stringify(kind)}, 'x')`); } catch { continue; }
  try { row.text = run(`optText(${JSON.stringify(kind)}, 'x')`); } catch {}
  if (row.text === undefined) row.text = null;
  if (choices[key]) {
    for (const v of Object.keys(choices[key])) { fresh({ rain: k }); const r2 = { kind, v, set: { rain: k } };
      r2.name = run(`optName(${JSON.stringify(kind)}, ${JSON.stringify(v)})`);
      try { r2.text = run(`optText(${JSON.stringify(kind)}, ${JSON.stringify(v)})`); } catch { r2.text = null; }
      out.words.push(r2); }
  }
}

// ---- help: every key the window can ask about, under every variant
const helpKeys = ['pause', 'sound', 'ask', 'label', 'theme', 'resetall', 'mode', 'palette', 'rain', 'font', 'transition', 'corner', 'masked',
  ...Object.keys(P.GROUP_HELP).map(g => 'reset:' + g), ...themes.map(t => 'theme:' + t),
  ...Object.keys(JSON.parse(JSON.stringify(run('Object.assign({}, FADERS)')))), ...Object.keys(run('Object.assign({}, SWITCHES)')),
  ...Object.values(reply.options).flat(), 'nonsense'];
for (const sv of stateVariants.concat([{ set: { rain: 'orb' } }, { set: { rain: 'pixel', font: Object.keys(choices.font)[1] } }, { set: { type_speed: 1, glass: 95 } }])) {
  for (const key of helpKeys) {
    fresh(sv.set, sv);
    let out1 = null;
    try { run(`said = null`); run(`help(${JSON.stringify(key)})`); out1 = run('said') ; } catch { out1 = null; }
    // the page's say() writes into the readout elements; read them back unless nothing was said
    const spoke = (() => { const [a, b] = run(`$('readout').children`); return a.textContent !== '' || b.textContent !== ''; })();
    out.help.push({ key, set: sv.set, cleared: !!sv.cleared, armed: !!sv.armed, muted: !!sv.muted, out: spoke ? readout() : null });
  }
}

// ---- set: step lists
const some = (o, n) => Object.keys(o).slice(0, n);
const fnames = Object.keys(reply.ranges), snames = ['commands_only', 'mask_user', 'mask_email', 'agent_claude', 'agent_gemini', 'agent_codex'];
const scripts = [];
const add = (set, steps, flags = {}) => scripts.push({ set, steps, flags });
add({}, [['palette', 'matrix']]);
add({}, [['palette', 'matrix'], ['palette', 'matrix']]);
add({}, [['glass', 80]]);
add({}, [['glass', 58]]);
add({}, [['commands_only', true]]);
add({}, [['paused', true]]);
add({}, [['paused', true], ['paused', false]]);
add({}, [['paused', true, true]]);
add({}, [['label', 'hello', true]]);
add({}, [['mode', 'art']]);
add({}, [['corner', 'top-left']]);
add({}, [['masked', 'stars']]);
add({ palette: 'matrix', glass: 80 }, [['theme', 'drafting']]);
add({ palette: 'matrix', glass: 80 }, [['theme', 'drafting']], { focus: 'theme' });
add({ palette: 'matrix', glass: 80 }, [['theme', 'phosphor']]);
add({ palette: 'matrix', glass: 80 }, [['theme', 'drafting'], ['theme', 'neon']]);
add({ theme: 'drafting' }, [['theme', 'neon']]);
add({ theme: 'drafting' }, [['theme', 'neon']], { focus: 'theme' });
add({ palette: 'matrix' }, [['theme', 'drafting'], ['glass', 70]], { cleared: true });
add({ rain: 'orb' }, [['orb_spin', 'fast']]);
add({}, [['glass', 70], ['type_speed', 9], ['linger', 3]], { focus: 'glass' });
add({}, [['glass', 70]], { focus: 'font' });
add({ font: Object.keys(choices.font)[2] }, [['font', Object.keys(choices.font)[4]]], { focus: 'font' });
add({}, [['palette', 'matrix']], { muted: true });
add({}, [['theme', 'neon']], { muted: true, focus: 'theme' });
add({ glass: 80 }, [['glass', 58]], { focus: 'glass' });
add({}, [['mask_user', false], ['mask_email', false]], { focus: 'mask_user' });
add({}, [['paused', true]], { focus: 'pause' });
add({ paused: true }, [['paused', false]], { focus: 'pause' });
add({}, [['agent_gemini', true]], { focus: 'agent_gemini' });
add({}, [['transition', Object.keys(choices.transition)[1]]], { focus: 'transition' });
add({}, [['rain', 'orb']], { focus: 'rain' });
add({ palette: 'matrix' }, [['palette', 'theme']], { cleared: true });
add({}, [['unknownkey', 5]]);
add({}, [['glass', 'high']]);
add({}, [['glass', null]]);
add({}, [['label', 'x'.repeat(5000)]]);
for (const s of scripts) {
  fresh(s.set, s.flags);
  const steps = [], snds = [];
  for (const [k, v, now] of s.steps) {
    run('timerCalls = 0');
    P.S && run(`set(${JSON.stringify(k)}, ${JSON.stringify(v)}, ${!!now})`);
    steps.push({ k, v, now: !!now, delay: run('timerDelay') });
  }
  const snd = run('sounds');
  const spoke = (() => { const [a, b] = run(`$('readout').children`); return a.textContent !== '' || b.textContent !== ''; })();
  const row = { ...flagsOf({ set: s.set, ...s.flags }), steps, S: copy(P.S), pending: copy(P.pending), cleared: !!P.cleared, sounds: copy(snd),
    readout: spoke ? readout() : { l1: '', l2: '', bad: false, face: null } };
  if (s.flags.focus) row.focus = s.flags.focus;
  out.sets.push(row);
}

// ---- resetGroup
for (const g of ['look', 'motion', 'feed', 'options']) {
  const variants = [{}, { palette: 'matrix' }, { glass: 80, type_speed: 9 }, { corner: 'top-left', mask_user: false, label: 'mine' },
    { rain: 'orb', orb_spin: 'fast' }, { palette: 'matrix', rain: 'orb', font: Object.keys(choices.font)[2], transition: Object.keys(choices.transition)[1] },
    { mode: 'art' }];
  for (const set of variants) for (const muted of [false, true]) {
    const flags = { muted };
    fresh(set, flags);
    run('timerCalls = 0; sounds = []; timerDelay = null');
    run(`resetGroup(${JSON.stringify(g)})`);
    const spoke = (() => { const [a, b] = run(`$('readout').children`); return a.textContent !== '' || b.textContent !== ''; })();
    out.groups.push({ set, ...(muted ? { muted: true } : {}), group: g, S: copy(P.S), pending: copy(P.pending), timer: run('timerCalls') > 0,
      sounds: copy(run('sounds')), readout: spoke ? readout() : { l1: '', l2: '', bad: false, face: null } });
  }
}

// ---- background options
const bgs = [...new Set(Object.values(reply.theme_rain).concat(Object.keys(reply.options)))];
bgs.push(null);
for (const bg of bgs) for (const t of (bg ? [themes[0]] : themes)) {
  const set = bg ? { rain: bg } : { theme: t };
  fresh(set);
  const keys = copy(P.GROUPS.options);
  const hidden = run(`$('opts').hidden`) === true;
  const title = run(`$('opts-t').textContent`);
  const kh = {};
  for (const k of keys) kh[k] = P.KNOB_HELP[k];
  out.opts.push({ set, keys, hidden, title, group_help: copy(P.GROUP_HELP.options), knob_help: kh });
}

fs.writeFileSync(path.join(root, 'tests', 'fixtures', 'settings_model.json'), JSON.stringify(out, null, 0) + '\n');
console.log(Object.fromEntries(Object.entries(out).map(([k, v]) => [k, v.length])));
