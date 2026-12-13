//! Material Design 3 styles for the dashboard, injected at start-up.
//! Colors are the same baseline M3 scheme the POS window uses.

pub const CSS: &str = r#"
@font-face { font-family: Roboto; font-weight: 400; src: url(/fonts/Roboto-Regular.ttf); font-display: swap; }
@font-face { font-family: Roboto; font-weight: 500; src: url(/fonts/Roboto-Medium.ttf); font-display: swap; }
@font-face { font-family: Roboto; font-weight: 700; src: url(/fonts/Roboto-Bold.ttf); font-display: swap; }

:root {
  --primary: #415f91; --on-primary: #ffffff; --primary-container: #d6e3ff; --on-primary-container: #284777;
  --secondary-container: #dae2f9; --on-secondary-container: #3e4759;
  --tertiary-container: #fcd7ff; --on-tertiary-container: #5d4062;
  --error: #ba1a1a; --on-error: #ffffff; --error-container: #ffdad6; --on-error-container: #93000a;
  --surface: #f9f9ff; --on-surface: #191c20; --on-surface-variant: #44474e;
  --surface-lowest: #ffffff; --surface-low: #f3f3fa; --surface-container: #ededf4; --surface-high: #e7e8ee; --surface-highest: #e2e2e9;
  --outline: #74777f; --outline-variant: #c4c6d0; --inverse-surface: #2e3036; --inverse-on-surface: #f0f0f7; --inverse-primary: #aac7ff;
  --shadow: 0 1px 2px rgba(0,0,0,.18), 0 1px 3px 1px rgba(0,0,0,.08);
  --ease: cubic-bezier(.2,0,0,1);
  color-scheme: light;
}
:root.dark {
  --primary: #aac7ff; --on-primary: #0a305f; --primary-container: #284777; --on-primary-container: #d6e3ff;
  --secondary-container: #3e4759; --on-secondary-container: #dae2f9;
  --tertiary-container: #5d4062; --on-tertiary-container: #fcd7ff;
  --error: #ffb4ab; --on-error: #690005; --error-container: #93000a; --on-error-container: #ffdad6;
  --surface: #111318; --on-surface: #e2e2e9; --on-surface-variant: #c4c6d0;
  --surface-lowest: #0c0e13; --surface-low: #191c20; --surface-container: #1d2024; --surface-high: #282a2f; --surface-highest: #33353a;
  --outline: #8e9099; --outline-variant: #44474e; --inverse-surface: #e2e2e9; --inverse-on-surface: #2e3036; --inverse-primary: #415f91;
  color-scheme: dark;
}
* { box-sizing: border-box; }
html, body { margin: 0; height: 100%; }
body { background: var(--surface); color: var(--on-surface); font: 400 14px/20px Roboto, system-ui, sans-serif; -webkit-font-smoothing: antialiased; }
button, input, select, textarea { font: inherit; color: inherit; }
a { color: var(--primary); }

/* type scale */
.display-s { font-size: 36px; line-height: 44px; font-weight: 400; }
.headline-m { font-size: 28px; line-height: 36px; font-weight: 400; margin: 0; }
.headline-s { font-size: 24px; line-height: 32px; font-weight: 400; margin: 0; }
.title-l { font-size: 22px; line-height: 28px; font-weight: 400; margin: 0; }
.title-m { font-size: 16px; line-height: 24px; font-weight: 500; letter-spacing: .15px; margin: 0; }
.title-s { font-size: 14px; line-height: 20px; font-weight: 500; letter-spacing: .1px; margin: 0; }
.label-l { font-size: 14px; line-height: 20px; font-weight: 500; letter-spacing: .1px; }
.label-m { font-size: 12px; line-height: 16px; font-weight: 500; letter-spacing: .5px; }
.body-s { font-size: 12px; line-height: 16px; letter-spacing: .4px; }
.muted { color: var(--on-surface-variant); }

/* layout */
.app { display: flex; min-height: 100vh; }
.rail { width: 88px; flex: none; display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 16px 0; background: var(--surface); position: sticky; top: 0; height: 100vh; }
.rail .spacer { flex: 1; }
.rail-item { display: flex; flex-direction: column; align-items: center; gap: 4px; width: 80px; border: 0; background: none; cursor: pointer; color: var(--on-surface-variant); padding: 0; }
.rail-item .ind { width: 56px; height: 32px; border-radius: 16px; display: grid; place-items: center; transition: background .2s var(--ease); }
.rail-item:hover .ind { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
.rail-item.active { color: var(--on-surface); }
.rail-item.active .ind { background: var(--secondary-container); color: var(--on-secondary-container); }
.rail-item .label-m { text-align: center; }
main { flex: 1; min-width: 0; padding: 24px 24px 96px; }
.page { max-width: 1200px; margin: 0 auto; display: flex; flex-direction: column; gap: 24px; }
.top { display: flex; align-items: center; gap: 16px; flex-wrap: wrap; min-height: 48px; }
.top .grow { flex: 1; }
.grid { display: grid; gap: 16px; }
.kpis { grid-template-columns: repeat(auto-fit, minmax(150px, 1fr)); }
.two { grid-template-columns: minmax(0, 2fr) minmax(0, 1fr); align-items: start; }
@media (max-width: 900px) { .two { grid-template-columns: 1fr; } }
@media (max-width: 640px) {
  .app { flex-direction: column-reverse; }
  .rail { width: 100%; height: 80px; flex-direction: row; justify-content: space-around; position: fixed; bottom: 0; top: auto; padding: 12px 0 16px; background: var(--surface-container); z-index: 5; }
  .rail .spacer, .rail .rail-extra { display: none; }
  .hide-sm { display: none; }
  td, th { padding: 10px 6px; }
  .actions-cell { white-space: normal !important; }
  .actions-cell .btn { padding: 0 8px; }
  .rail { gap: 0; padding: 10px 4px 14px; }
  .rail-item { flex: 1; min-width: 0; width: auto; }
  .rail-item .ind { width: 48px; }
  .rail-item .label-m { font-size: 10.5px; letter-spacing: 0; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  main { padding: 16px 16px 112px; }
}

/* cards */
.card { background: var(--surface-low); border-radius: 12px; padding: 16px; display: flex; flex-direction: column; gap: 12px; min-width: 0; }
.card.filled { background: var(--surface-highest); }
.card.outlined { background: var(--surface); border: 1px solid var(--outline-variant); }
.kpi .value { font-size: 28px; line-height: 36px; font-weight: 400; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
@media (max-width: 640px) { .kpi .value { font-size: 22px; line-height: 28px; } }
.kpi.hero { background: var(--primary-container); color: var(--on-primary-container); }
.kpi.hero .muted { color: inherit; opacity: .8; }

/* buttons */
.btn { height: 40px; padding: 0 24px; border-radius: 20px; border: 0; display: inline-flex; align-items: center; justify-content: center; gap: 8px; cursor: pointer; font-weight: 500; letter-spacing: .1px; position: relative; overflow: hidden; white-space: nowrap; text-decoration: none; transition: box-shadow .2s var(--ease); }
.btn::after { content: ""; position: absolute; inset: 0; background: currentColor; opacity: 0; transition: opacity .15s; }
.btn:hover::after { opacity: .08; } .btn:active::after { opacity: .12; }
.btn:disabled { cursor: default; opacity: .38; }
.btn.filled { background: var(--primary); color: var(--on-primary); }
.btn.filled:hover { box-shadow: var(--shadow); }
.btn.tonal { background: var(--secondary-container); color: var(--on-secondary-container); }
.btn.outlined { background: none; color: var(--primary); border: 1px solid var(--outline); padding: 0 23px; }
.btn.text { background: none; color: var(--primary); padding: 0 12px; }
.btn.danger { background: var(--error); color: var(--on-error); }
.btn.icon { width: 40px; padding: 0; }
.fab { position: fixed; right: 24px; bottom: 24px; height: 56px; padding: 0 20px 0 16px; border-radius: 16px; background: var(--primary-container); color: var(--on-primary-container); box-shadow: 0 4px 8px 3px rgba(0,0,0,.15), 0 1px 3px rgba(0,0,0,.3); z-index: 4; }
@media (max-width: 640px) { .fab { bottom: 96px; right: 16px; } }

/* chips */
.chips { display: flex; gap: 8px; flex-wrap: wrap; }
.chip { height: 32px; padding: 0 16px; border-radius: 8px; border: 1px solid var(--outline-variant); background: none; cursor: pointer; display: inline-flex; align-items: center; gap: 8px; color: var(--on-surface-variant); font-weight: 500; }
.chip:hover { background: color-mix(in srgb, var(--on-surface) 8%, transparent); }
.chip.on { background: var(--secondary-container); color: var(--on-secondary-container); border-color: transparent; padding-left: 8px; }

/* outlined text field */
.field { position: relative; display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.field input, .field select, .field textarea { height: 56px; padding: 0 16px; border-radius: 4px; border: 1px solid var(--outline); background: transparent; outline: none; width: 100%; transition: border-color .15s; }
.field textarea { height: 88px; padding: 16px; resize: vertical; }
.field input:hover, .field select:hover { border-color: var(--on-surface); }
.field input:focus, .field select:focus, .field textarea:focus { border: 2px solid var(--primary); padding: 0 15px; }
.field textarea:focus { padding: 15px; }
.field label { position: absolute; left: 12px; top: -8px; padding: 0 4px; background: var(--fieldbg, var(--surface)); font-size: 12px; line-height: 16px; color: var(--on-surface-variant); pointer-events: none; }
.field:focus-within label { color: var(--primary); }
.field .support { font-size: 12px; line-height: 16px; padding: 0 16px; color: var(--on-surface-variant); }
.field.err input { border-color: var(--error); } .field.err label, .field.err .support { color: var(--error); }
.card .field { --fieldbg: var(--surface-low); }
.dialog .field { --fieldbg: var(--surface-high); }
.form { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 20px 16px; }

/* switch */
.switch-row { display: flex; align-items: center; gap: 16px; min-height: 56px; }
.switch-row .grow { flex: 1; }
.switch { width: 52px; height: 32px; border-radius: 16px; border: 2px solid var(--outline); background: var(--surface-highest); position: relative; cursor: pointer; flex: none; padding: 0; transition: background .2s var(--ease), border-color .2s var(--ease); }
.switch::before { content: ""; position: absolute; width: 16px; height: 16px; border-radius: 50%; background: var(--outline); left: 6px; top: 6px; transition: all .2s var(--ease); }
.switch.on { background: var(--primary); border-color: var(--primary); }
.switch.on::before { width: 24px; height: 24px; left: 22px; top: 2px; background: var(--on-primary); }

/* lists & tables */
.list { display: flex; flex-direction: column; }
.list-item { display: flex; align-items: center; gap: 16px; min-height: 56px; padding: 8px 0; border-bottom: 1px solid var(--outline-variant); }
.list-item:last-child { border-bottom: 0; }
.list-item .grow { flex: 1; min-width: 0; }
.list-item .grow > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.avatar { width: 40px; height: 40px; border-radius: 20px; background: var(--primary-container); color: var(--on-primary-container); display: grid; place-items: center; font-weight: 500; flex: none; }
table { width: 100%; border-collapse: collapse; }
th { text-align: left; font-size: 12px; font-weight: 500; color: var(--on-surface-variant); padding: 8px 12px; border-bottom: 1px solid var(--outline-variant); }
td { padding: 12px; border-bottom: 1px solid var(--outline-variant); vertical-align: middle; }
tr:last-child td { border-bottom: 0; }
tbody tr { cursor: pointer; } tbody tr:hover { background: color-mix(in srgb, var(--on-surface) 5%, transparent); }
.actions-cell { white-space: nowrap; }
.num { text-align: right; font-variant-numeric: tabular-nums; white-space: nowrap; }
.table-wrap { overflow-x: auto; }
.badge { display: inline-flex; height: 20px; padding: 0 8px; border-radius: 10px; font-size: 11px; font-weight: 500; align-items: center; }
.badge.low { background: var(--tertiary-container); color: var(--on-tertiary-container); }
.badge.out { background: var(--error-container); color: var(--on-error-container); }

/* chart */
.chart { display: flex; align-items: flex-end; gap: 4px; height: 200px; padding-top: 8px; }
.chart .bar { flex: 1; min-width: 2px; display: flex; flex-direction: column; align-items: center; justify-content: flex-end; gap: 6px; height: 100%; }
.chart .fill { width: 100%; max-width: 40px; border-radius: 8px 8px 2px 2px; background: var(--primary); min-height: 2px; transition: height .4s var(--ease); }
.chart .fill.zero { background: var(--surface-highest); }
.chart .tick { font-size: 10px; color: var(--on-surface-variant); height: 12px; white-space: nowrap; }

/* dialog / snackbar / progress */
.scrim { position: fixed; inset: 0; background: rgba(0,0,0,.32); display: grid; place-items: center; z-index: 10; padding: 16px; animation: fade .2s var(--ease); }
.dialog { background: var(--surface-high); border-radius: 28px; padding: 24px; width: min(560px, 100%); max-height: calc(100vh - 32px); overflow: auto; display: flex; flex-direction: column; gap: 16px; animation: pop .25s var(--ease); }
.dialog .actions { display: flex; justify-content: flex-end; gap: 8px; padding-top: 8px; }
.dialog .actions .grow { flex: 1; }
.snackbar { position: fixed; left: 50%; bottom: 24px; transform: translateX(-50%); background: var(--inverse-surface); color: var(--inverse-on-surface); padding: 14px 16px; border-radius: 4px; min-width: 280px; max-width: 560px; box-shadow: 0 4px 8px 3px rgba(0,0,0,.15); z-index: 20; animation: rise .25s var(--ease); }
@media (max-width: 640px) { .snackbar { bottom: 96px; } }
.progress { height: 4px; border-radius: 2px; background: var(--secondary-container); overflow: hidden; position: relative; }
.progress::after { content: ""; position: absolute; top: 0; bottom: 0; width: 40%; background: var(--primary); border-radius: 2px; animation: indet 1.2s infinite var(--ease); }
@keyframes indet { from { left: -40%; } to { left: 100%; } }
@keyframes fade { from { opacity: 0; } }
@keyframes pop { from { opacity: 0; transform: scale(.94); } }
@keyframes rise { from { opacity: 0; transform: translate(-50%, 12px); } }

/* login */
.login { min-height: 100vh; display: grid; place-items: center; padding: 16px; }
.login .card { width: min(400px, 100%); padding: 32px 24px 24px; gap: 20px; background: var(--surface-container); border-radius: 28px; }
.login .card .field { --fieldbg: var(--surface-container); }
.error-text { color: var(--error); }
.empty { padding: 32px 0; text-align: center; color: var(--on-surface-variant); }
/* settings & editors */
.two-even { grid-template-columns: repeat(auto-fit, minmax(380px, 1fr)); align-items: start; }
@media (max-width: 640px) { .two-even { grid-template-columns: 1fr; } }
.form.four { grid-template-columns: repeat(auto-fit, minmax(110px, 1fr)); }
details summary { cursor: pointer; color: var(--primary); padding: 8px 0; }
.savebar { position: sticky; bottom: 16px; z-index: 6; display: flex; align-items: center; gap: 8px; padding: 8px 8px 8px 20px; border-radius: 28px; background: var(--inverse-surface); color: var(--inverse-on-surface); box-shadow: 0 4px 8px 3px rgba(0,0,0,.15); animation: rise .25s var(--ease); }
.savebar .grow { flex: 1; }
.savebar .btn.text { color: var(--inverse-primary); }
@media (max-width: 640px) { .savebar { bottom: 96px; } }
.picker { display: flex; align-items: center; gap: 12px; flex-wrap: wrap; }
.picker .grow { flex: 1; min-width: 180px; }
.thumb { width: 56px; height: 56px; font-size: 10px; text-align: center; border-radius: 12px; background: var(--surface-highest); display: grid; place-items: center; overflow: hidden; flex: none; }
.thumb img { max-width: 100%; max-height: 100%; }
.gallery { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 12px; }
.gallery .tile { background: var(--surface-highest); border-radius: 12px; padding: 8px; display: flex; flex-direction: column; gap: 4px; position: relative; }
.gallery img { width: 100%; height: 90px; object-fit: contain; background: #fff; border-radius: 8px; }
.gallery .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; padding-right: 36px; }
.gallery .tile .btn { position: absolute; right: 4px; bottom: 2px; }
label.btn.disabled { opacity: .38; pointer-events: none; }
td.pos { color: #2e7d32; } td.neg { color: var(--error); }
:root.dark td.pos { color: #81c995; }
.designer { display: grid; grid-template-columns: minmax(0, 1fr) 380px; gap: 16px; align-items: start; }
@media (max-width: 900px) { .designer { grid-template-columns: 1fr; } }
.preview-col { position: sticky; top: 16px; }
.preview .paper { background: #e9e9e9; border-radius: 12px; padding: 16px; display: grid; justify-items: center; max-height: calc(100vh - 140px); overflow: auto; }
.preview .paper img { width: 100%; max-width: 320px; background: #fff; box-shadow: 0 1px 4px rgba(0,0,0,.25); image-rendering: auto; }
.el { border-bottom: 1px solid var(--outline-variant); }
.el:last-child { border-bottom: 0; }
.el-head { display: flex; align-items: center; gap: 12px; padding: 10px 0; cursor: pointer; }
.el-head .grow { flex: 1; min-width: 0; }
.el-head .grow > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.el-body { display: flex; flex-direction: column; gap: 16px; padding: 8px 0 20px; }
.page.wide { max-width: none; }
.screen-bar { display: flex; gap: 16px; align-items: center; flex-wrap: wrap; justify-content: space-between; }
.type-box { display: flex; gap: 8px; align-items: center; min-width: min(420px, 100%); }
.screen { background: #000; border-radius: 12px; overflow: hidden; outline: none; display: grid; place-items: center; min-height: 200px; }
.screen:focus { box-shadow: 0 0 0 3px var(--primary); }
.screen img { max-width: 100%; max-height: calc(100vh - 220px); display: block; cursor: crosshair; touch-action: none; user-select: none; }
svg.i { width: 24px; height: 24px; fill: none; stroke: currentColor; stroke-width: 2; stroke-linecap: round; stroke-linejoin: round; flex: none; }
.btn svg.i { width: 18px; height: 18px; }
"#;
