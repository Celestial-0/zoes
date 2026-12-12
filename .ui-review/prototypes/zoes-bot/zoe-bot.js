/**
 * <zoe-bot> — the Zoes mascot family, drawn from the app's own mascot layers
 * (packages/desktop/crates/theme/assets/icons/mascot-*.svg) with a body colour, an antenna light and a role accessory.
 *
 *   <zoe-bot body="ink" light="mint" acc="glasses" state="idle" style="width:120px"></zoe-bot>
 *   el.play('celebrate')   // idle appear hello think point celebrate oops sleep
 */
const BODY_D = 'M26 130C26 78 60 46 104 46C150 46 178 80 178 128C178 152 166 166 150 162C138 159 134 148 120 150C106 152 104 168 88 168C72 168 70 152 56 154C42 156 26 156 26 130Z';
const ANT_D = 'M110 48C112 36 118 28 127 23';
const SHEEN_D = 'M40 112C42 80 66 58 98 56C78 66 60 86 54 114C52 124 40 124 40 112Z';

export const BODIES = { ink: '#1a1a1e', cream: '#ebe5da', clay: '#6b3d2c', red: '#d6403f', orange: '#e8661f', amber: '#f2b13a', moss: '#1f3a2e', teal: '#138277', sky: '#1d3352', blue: '#2f6bd8', plum: '#34284f', violet: '#7a52d9', pink: '#df3f8c', slate: '#5b6170' };
export const PALETTE = ['ink', 'cream', 'clay', 'red', 'orange', 'amber', 'moss', 'teal', 'blue', 'violet', 'pink', 'slate'];
export const LIGHTS = { mint: '#8ee6cc', amber: '#ffc15e', lilac: '#b9a2ff', coral: '#ff8a7a', leaf: '#8fdc7a', sky: '#7cc4ff', rose: '#ff9ac1' };
export const ACCS = { none: 'None', glasses: 'Glasses', monocle: 'Monocle', headphones: 'Headphones', sprout: 'Sprout', band: 'Medic band', feather: 'Feather' };
const AMBER = '#ffb224', RED = '#ff6b6b';

const ACC = {
  none: () => '',
  glasses: (c) => `<g transform="rotate(8 104 99)"><g fill="rgba(255,255,255,.08)" stroke="${c.metal}" stroke-width="4.5"><rect x="69" y="72" width="35" height="52" rx="14"/><rect x="105" y="72" width="35" height="52" rx="14"/></g><path d="M103 94h3M69 92l-14-6M140 92l14-6" stroke="${c.metal}" stroke-width="4.5" stroke-linecap="round" fill="none"/></g>`,
  monocle: () => `<circle cx="122.5" cy="100" r="27" fill="rgba(255,255,255,.07)" stroke="#e8c36a" stroke-width="4.5"/><path d="M146 114c8 10 10 22 6 34" fill="none" stroke="#e8c36a" stroke-width="2.5" stroke-dasharray="3 3.5" stroke-linecap="round"/>`,
  headphones: (c) => `<path d="M36 108C36 22 172 20 172 106" fill="none" stroke="${c.metal}" stroke-width="7" stroke-linecap="round"/><rect x="20" y="92" width="22" height="42" rx="10" fill="${c.light}"/><rect x="166" y="90" width="22" height="42" rx="10" fill="${c.light}"/><rect x="20" y="92" width="22" height="42" rx="10" fill="none" stroke="rgba(0,0,0,.25)" stroke-width="2"/><rect x="166" y="90" width="22" height="42" rx="10" fill="none" stroke="rgba(0,0,0,.25)" stroke-width="2"/>`,
  sprout: () => `<path d="M116 38C103 33 96 22 98 12C109 13 118 24 116 38Z" fill="#7bd88f"/><path d="M119 31C129 21 142 20 150 25C143 35 130 37 119 31Z" fill="#5fbf6f"/>`,
  band: () => `<path d="M42 82C70 56 140 54 170 80" fill="none" stroke="#f4f2ee" stroke-width="13" stroke-linecap="round"/><g fill="${RED}"><rect x="101" y="50" width="8" height="18" rx="1.5"/><rect x="96" y="55" width="18" height="8" rx="1.5"/></g>`,
  feather: () => `<g transform="rotate(-24 70 64)"><path d="M70 66C54 44 56 18 70 2C80 20 80 46 70 66Z" fill="#f4f2ee"/><path d="M70 64C70 46 70 26 70 10" stroke="#c9c2b4" stroke-width="2" fill="none"/><path d="M70 30l-7-5M70 40l-8-5M70 50l-7-4M70 34l7-5M70 44l7-5" stroke="#c9c2b4" stroke-width="1.5" fill="none" stroke-linecap="round"/></g>`,
};

/* motion */
const E = { l: (t) => t, o: (t) => 1 - (1 - t) * (1 - t), i: (t) => t * t, s: (t) => 0.5 - 0.5 * Math.cos(Math.PI * t) };
function kf(keys, t) {
  if (t <= keys[0][0]) return keys[0][1];
  for (let i = 1; i < keys.length; i++) {
    const [t1, v1, e = 's'] = keys[i];
    if (t <= t1) { const [t0, v0] = keys[i - 1]; return v0 + (v1 - v0) * E[e]((t - t0) / (t1 - t0 || 1)); }
  }
  return keys[keys.length - 1][1];
}
const STATES = {
  idle: { dur: 3.6, loop: 0 },
  appear: { dur: 0.8, next: 'idle' },
  hello: { dur: 1.8, next: 'idle' },
  think: { dur: 2.4, loop: 0 },
  point: { dur: 1.8, loop: 0 },
  celebrate: { dur: 2.2, next: 'idle' },
  oops: { dur: 2.6, loop: 0.8 },
  sleep: { dur: 4.4, loop: 0 },
};
const GLANCE = [5, 1];
const reduced = typeof matchMedia !== 'undefined' ? matchMedia('(prefers-reduced-motion: reduce)') : { matches: false };
const rnd = (i, k) => { const x = Math.sin(i * 12.9898 + k * 78.233) * 43758.5453; return x - Math.floor(x); };
const CONF = Array.from({ length: 18 }, (_, i) => ({ a: -Math.PI / 2 + (rnd(i, 1) - 0.5) * 2.4, v: 90 + rnd(i, 2) * 90, r: rnd(i, 3) * 360, w: rnd(i, 4) * 720 - 360, c: i % 6 }));

function frame(name, t, seed) {
  const f = { sx: 1, sy: 1, tx: 0, ty: 0, rot: 0, op: 1, eyes: 'open', look: GLANCE, lid: 1, light: null, lightOp: 1, halo: 0.42, rings: [], fx: null, ft: 0 };
  const blink = () => { const u = ((t + seed * 1.7) % 3.7) / 0.13; if (u < 1) f.lid = 1 - 0.9 * (1 - Math.abs(2 * u - 1)); };
  const rings = (period, color) => {
    for (const d of [0, 0.18]) { const u = ((t / period) % 1 - d) / 0.55; if (u > 0 && u < 1) f.rings.push([8 + 18 * (1 - (1 - u) ** 3), 0.75 * (1 - u), color]); }
  };
  switch (name) {
    case 'idle':
      f.sy = 1 + 0.014 * Math.sin((2 * Math.PI * t) / 3.6); f.sx = 1 - 0.006 * Math.sin((2 * Math.PI * t) / 3.6);
      f.rot = 0.6 * Math.sin((2 * Math.PI * t) / 3.6);
      blink(); f.halo = 0.34 + 0.1 * Math.sin((2 * Math.PI * t) / 3.6);
      if (((t + seed * 3) % 9) > 6.8) f.look = [-3, 1];
      break;
    case 'appear':
      f.op = Math.min(1, t / 0.1);
      f.sy = kf([[0, 0.2], [0.3, 1.12, 'o'], [0.48, 0.93], [0.64, 1.03], [0.8, 1]], t);
      f.sx = kf([[0, 0.2], [0.3, 0.95, 'o'], [0.48, 1.07], [0.64, 0.99], [0.8, 1]], t);
      f.fx = 'sparkle'; f.ft = t - 0.25;
      break;
    case 'hello':
      f.eyes = t > 0.12 && t < 1.55 ? 'happy' : 'open';
      f.rot = kf([[0, 0], [0.3, -4, 'o'], [0.55, 4], [0.8, -3], [1.05, 3], [1.3, -1.5], [1.55, 0]], t);
      f.sy = kf([[0, 1], [0.12, 0.92, 'o'], [0.28, 1.06, 'o'], [0.45, 0.99], [0.6, 1]], t);
      f.sx = 2 - f.sy;
      f.ty = kf([[0, 0], [0.12, 0], [0.28, -9, 'o'], [0.46, 0, 'i']], t);
      f.fx = 'sparkle'; f.ft = t - 0.3;
      break;
    case 'think':
      f.rot = 1.5 * Math.sin((2 * Math.PI * t) / 2.4); f.ty = -2 * (0.5 - 0.5 * Math.cos((2 * Math.PI * t) / 2.4));
      f.look = [-4, -5]; rings(2.4);
      break;
    case 'point':
      f.sy = kf([[0, 1], [0.1, 0.93, 'o'], [0.24, 1.05, 'o'], [0.4, 0.99], [0.55, 1]], t); f.sx = 2 - f.sy;
      f.ty = kf([[0, 0], [0.1, 0], [0.24, -9, 'o'], [0.42, 0, 'i']], t);
      f.look = [7, 0]; f.light = AMBER; f.lightOp = 0.55 + 0.45 * Math.cos((2 * Math.PI * t) / 0.9); f.halo = 0.5; rings(1.8, AMBER); blink();
      break;
    case 'celebrate':
      f.eyes = t > 0.2 && t < 2 ? 'happy' : 'open';
      f.sy = kf([[0, 1], [0.2, 0.84, 'o'], [0.36, 1.12, 'o'], [0.56, 1.02], [0.74, 1.06, 'i'], [0.82, 0.86, 'o'], [0.96, 1.05, 'o'], [1.1, 0.98], [1.24, 1]], t);
      f.sx = kf([[0, 1], [0.2, 1.12, 'o'], [0.36, 0.92, 'o'], [0.56, 0.99], [0.74, 0.96, 'i'], [0.82, 1.13, 'o'], [0.96, 0.97, 'o'], [1.1, 1.01], [1.24, 1]], t);
      f.ty = kf([[0, 0], [0.2, 0], [0.5, -34, 'o'], [0.8, 0, 'i'], [1, -6, 'o'], [1.12, 0, 'i']], t);
      f.rot = kf([[0, 0], [0.5, -5, 'o'], [0.8, 0, 'i'], [1, 3, 'o'], [1.12, 0, 'i']], t);
      f.halo = 0.6; f.fx = 'confetti'; f.ft = t - 0.42;
      break;
    case 'oops':
      f.tx = kf([[0, 0], [0.1, 6, 'o'], [0.2, -5], [0.3, 4], [0.4, -2.5], [0.5, 1], [0.6, 0]], t);
      f.sy = t < 0.34 ? kf([[0, 1], [0.08, 0.9, 'o'], [0.22, 1.03, 'o'], [0.34, 0.97]], t) : 0.97 + 0.008 * Math.sin((2 * Math.PI * t) / 1.8);
      f.sx = 2 - f.sy; f.eyes = 'squint'; f.look = [2, 6]; f.light = RED; f.halo = 0.4;
      break;
    case 'sleep':
      f.sy = 1 + 0.03 * (0.5 - 0.5 * Math.cos((2 * Math.PI * t) / 4.4)); f.sx = 1 + 0.012 * (0.5 - 0.5 * Math.cos((2 * Math.PI * t) / 4.4));
      f.eyes = 'closed'; f.lightOp = 0.22; f.halo = 0; f.fx = 'zzz'; f.ft = t;
      break;
  }
  if (reduced.matches) { Object.assign(f, { sx: 1, sy: 1, tx: 0, ty: 0, rot: 0, op: 1, rings: [] }); if (f.fx !== 'zzz') f.fx = null; }
  return f;
}

const SPARK = 'M0-7L1.6-1.6 7 0 1.6 1.6 0 7-1.6 1.6-7 0-1.6-1.6Z';
const all = new Set();
let raf = 0, count = 0;
const tick = () => { raf = 0; const now = performance.now() / 1000; for (const el of all) el.draw(now); if (all.size) raf = requestAnimationFrame(tick); };

export class ZoeBot extends HTMLElement {
  static get observedAttributes() { return ['body', 'light', 'acc', 'state', 'tight']; }
  constructor() {
    super();
    this.seed = ++count;
    this.s = { name: this.getAttribute('state') || 'idle', t0: performance.now() / 1000 };
    this.pokeAt = -9;
    this.attachShadow({ mode: 'open' }).innerHTML = `<style>:host{display:inline-block;position:relative;aspect-ratio:1/1;width:120px;-webkit-tap-highlight-color:transparent;user-select:none}svg{position:absolute;inset:0;width:100%;height:100%;overflow:visible}</style><svg viewBox="0 0 200 200" aria-hidden="true"></svg>`;
    this.svg = this.shadowRoot.querySelector('svg');
    this.addEventListener('pointerdown', () => { if (this.getAttribute('poke') !== 'off') this.pokeAt = performance.now() / 1000; });
  }
  connectedCallback() {
    this.build();
    // still: drawn once, for avatars in long lists and messages.
    if (this.hasAttribute('still')) return;
    all.add(this); if (!raf) raf = requestAnimationFrame(tick);
  }
  disconnectedCallback() { all.delete(this); }
  attributeChangedCallback(n, o, v) {
    if (n === 'state') { if (v && v !== this.s.name) this.play(v); return; }
    if (o !== v && this.isConnected) this.build();
  }
  get state() { return this.s.name; }
  play(name) { if (!STATES[name]) name = 'idle'; this.s = { name, t0: performance.now() / 1000 }; return this; }
  colors() {
    const body = BODIES[this.getAttribute('body')] || this.getAttribute('body') || BODIES.ink;
    const light = LIGHTS[this.getAttribute('light')] || this.getAttribute('light') || LIGHTS.mint;
    const [r, g, bl] = [1, 3, 5].map((i) => parseInt(body.slice(i, i + 2), 16));
    const pale = 0.299 * r + 0.587 * g + 0.114 * bl > 165;
    return { body, light, eye: pale ? '#1a1a1e' : '#f4f2ee', sheen: pale ? 'rgba(0,0,0,.07)' : 'rgba(255,255,255,.12)', rim: pale ? 'rgba(0,0,0,.18)' : 'rgba(255,255,255,.16)', metal: pale ? '#5b5650' : '#e8e3da' };
  }
  build() {
    const c = this.colors(), acc = this.getAttribute('acc') || 'none';
    const stem = acc === 'sprout' ? '#5fbf6f' : c.body;
    this.svg.innerHTML = `
      <ellipse class="sh" cx="104" cy="172" rx="58" ry="5" fill="#000" opacity=".3"/>
      <g class="fig">
        <circle class="halo" cx="131" cy="19" r="17" fill="${c.light}"/>
        <g class="rings" fill="none" stroke-width="2.4"><circle cx="131" cy="19"/><circle cx="131" cy="19"/></g>
        <path d="${ANT_D}" stroke="${stem}" stroke-width="7" fill="none" stroke-linecap="round"/>
        <circle cx="131" cy="19" r="11" fill="${stem}"/>
        <path d="${BODY_D}" fill="${c.body}" stroke="${c.rim}" stroke-width="1.5"/>
        <path d="${SHEEN_D}" fill="${c.sheen}"/>
        <circle class="light" cx="131" cy="19" r="6.5" fill="${c.light}"/>
        <g class="eyes" fill="${c.eye}">
          <g class="open"><rect x="76" y="76" width="21" height="44" rx="10.5" transform="rotate(8 86.5 98)"/><rect x="112" y="78" width="21" height="44" rx="10.5" transform="rotate(8 122.5 100)"/></g>
          <g class="happy" fill="none" stroke="${c.eye}" stroke-width="10" stroke-linecap="round"><path d="M75 104q11-17 22 0" transform="rotate(8 86 98)"/><path d="M111 106q11-17 22 0" transform="rotate(8 122 100)"/></g>
          <g class="closed" fill="none" stroke="${c.eye}" stroke-width="8" stroke-linecap="round"><path d="M76 104q10.5 8 21 0" transform="rotate(8 86 98)"/><path d="M112 106q10.5 8 21 0" transform="rotate(8 122 100)"/></g>
          <g class="squint"><rect x="76" y="90" width="21" height="22" rx="10.5" transform="rotate(14 86.5 98)"/><rect x="112" y="92" width="21" height="22" rx="10.5" transform="rotate(2 122.5 100)"/></g>
        </g>
        <g class="acc">${ACC[acc] ? ACC[acc](c) : ''}</g>
      </g>
      <g class="fx"></g>`;
    // tight: crop to the figure for avatars; the default box leaves room for hops, rings and confetti.
    this.svg.setAttribute('viewBox', this.hasAttribute('tight') ? '20 8 166 166' : '0 0 200 200');
    const q = (s) => this.svg.querySelector(s);
    this.$ = { sh: q('.sh'), fig: q('.fig'), halo: q('.halo'), rings: [...this.svg.querySelectorAll('.rings circle')], light: q('.light'), eyes: q('.eyes'),
      open: q('.open'), happy: q('.happy'), closed: q('.closed'), squint: q('.squint'), fx: q('.fx') };
    this.c = c; this.fxKind = null;
    this.draw(performance.now() / 1000);
  }
  draw(now) {
    if (!this.$) return;
    let st = STATES[this.s.name], t = now - this.s.t0;
    if (st.next && t >= st.dur) { const ended = this.s.name; this.play(st.next); this.dispatchEvent(new CustomEvent('done', { detail: { state: ended } })); st = STATES[this.s.name]; t = 0; }
    else if (!st.next && t > st.dur) t = st.loop + ((t - st.loop) % (st.dur - st.loop));
    const f = frame(this.s.name, t, this.seed);
    const pk = now - this.pokeAt;
    if (pk < 0.45 && !reduced.matches) { const p = kf([[0, 1], [0.07, 0.86, 'o'], [0.2, 1.07, 'o'], [0.32, 0.97], [0.44, 1]], pk); f.sy *= p; f.sx *= 2 - p; }
    const $ = this.$;
    $.fig.setAttribute('transform', `translate(${f.tx} ${f.ty}) translate(104 168) rotate(${f.rot}) scale(${f.sx} ${f.sy}) translate(-104 -168)`);
    $.fig.setAttribute('opacity', f.op);
    const lift = Math.min(1, Math.max(0, -f.ty / 40));
    $.sh.setAttribute('rx', 58 * f.sx * (1 - 0.35 * lift)); $.sh.setAttribute('opacity', 0.3 * f.op * (1 - 0.6 * lift));
    $.halo.setAttribute('opacity', f.halo); $.halo.setAttribute('fill', f.light || this.c.light);
    $.light.setAttribute('fill', f.light || this.c.light); $.light.setAttribute('opacity', f.lightOp);
    $.rings.forEach((r, i) => { const g = f.rings[i]; r.setAttribute('r', g ? g[0] : 0); r.setAttribute('opacity', g ? g[1] : 0); r.setAttribute('stroke', (g && g[2]) || this.c.light); });
    for (const k of ['open', 'happy', 'closed', 'squint']) $[k].style.display = f.eyes === k ? '' : 'none';
    $.eyes.setAttribute('transform', `translate(${f.look[0]} ${f.look[1]})`);
    $.open.setAttribute('transform', `translate(0 99) scale(1 ${f.lid}) translate(0 -99)`);
    this.fx(f.fx, f.ft);
  }
  fx(kind, t) {
    const g = this.$.fx;
    if (kind !== this.fxKind) {
      this.fxKind = kind;
      const pal = [this.c.light, '#ffb224', '#7c85e3', '#3dd68c', '#ff8fb0', '#f4f2ee'];
      g.innerHTML = kind === 'confetti' ? CONF.map((p) => `<rect x="-3" y="-5" width="6" height="10" rx="1.5" fill="${pal[p.c]}"/>`).join('')
        : kind === 'zzz' ? [0, 1, 2].map(() => `<text font-family="-apple-system,system-ui,sans-serif" font-weight="800" fill="${this.c.light}">z</text>`).join('')
        : kind === 'sparkle' ? [0, 1, 2].map(() => `<path d="${SPARK}" fill="${this.c.light}"/>`).join('') : '';
    }
    if (!kind) return;
    const kids = [...g.children];
    if (kind === 'confetti') kids.forEach((el, i) => {
      const p = CONF[i];
      if (t < 0 || t > 1.6) { el.setAttribute('opacity', 0); return; }
      const x = 104 + Math.cos(p.a) * p.v * t, y = 60 + Math.sin(p.a) * p.v * t + 160 * t * t;
      el.setAttribute('transform', `translate(${x} ${y}) rotate(${p.r + p.w * t})`); el.setAttribute('opacity', t > 1.1 ? 1 - (t - 1.1) / 0.5 : 1);
    });
    if (kind === 'zzz') kids.forEach((el, i) => {
      const u = ((t + i * 0.8) % 2.4) / 2.4;
      el.setAttribute('x', 150 + 18 * u + i * 2); el.setAttribute('y', 40 - 40 * u); el.setAttribute('font-size', 14 + 10 * u + i * 2);
      el.setAttribute('opacity', u < 0.15 ? u / 0.15 : 1 - (u - 0.15) / 0.85);
    });
    if (kind === 'sparkle') kids.forEach((el, i) => {
      const u = (t - i * 0.08) / 0.6, at = [[40, 52], [168, 60], [150, 6]][i];
      const s = u > 0 && u < 1 ? Math.sin(Math.PI * u) * (1.1 - i * 0.15) : 0;
      el.setAttribute('transform', `translate(${at[0]} ${at[1]}) scale(${s})`);
    });
  }
}
if (!customElements.get('zoe-bot')) customElements.define('zoe-bot', ZoeBot);
