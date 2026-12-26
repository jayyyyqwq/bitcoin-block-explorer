'use strict';
const view = document.querySelector('#view');

// Builds an element. Text is always set as text, never as markup.
function el(tag, props = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props)) {
    if (name.startsWith('on')) node.addEventListener(name.slice(2), value);
    else node.setAttribute(name, value);
  }
  node.append(...children.flat().filter(child => child != null));
  return node;
}
const number = n => n.toLocaleString('en-US');
const btc = sats => (sats / 1e8).toLocaleString('en-US', { maximumFractionDigits: 8 }) + ' BTC';
const short = text => text.length > 24 ? text.slice(0, 12) + '…' + text.slice(-8) : text;
const TYPES = { p2pkh: 'P2PKH', p2sh: 'P2SH', p2wpkh: 'P2WPKH', p2wsh: 'P2WSH', p2tr: 'Taproot', op_return: 'OP_RETURN', unknown: 'Other', 'p2sh-p2wpkh': 'P2SH-P2WPKH', 'p2sh-p2wsh': 'P2SH-P2WSH', p2tr_keypath: 'Taproot key', p2tr_scriptpath: 'Taproot script', coinbase: 'New coins' };
const WARNINGS = { HIGH_FEE: 'Unusually high fee', DUST_OUTPUT: 'Has an output too small to be worth spending', UNKNOWN_OUTPUT_SCRIPT: 'Has a non-standard output', RBF_SIGNALING: 'Can be replaced before confirming' };
const GROUPS = { header: 'Settings', count: 'Counts and lengths', source: 'Coin being spent', unlock: 'Unlocking script', amount: 'Amount', lock: 'Locking script', witness: 'Witness' };

async function api(path, options) {
  const reply = await (await fetch('/api/' + path, options)).json();
  if (!reply.ok) throw new Error(reply.error.message);
  return reply;
}
const figures = pairs => el('div', { class: 'figures' }, pairs.map(([label, value]) => el('div', {}, el('b', {}, value), el('span', {}, label))));
const txLink = id => el('a', { class: 'mono', href: '#/tx/' + id, title: id }, short(id));
const table = (heads, rows) => el('div', { class: 'scroll' }, el('table', {}, el('thead', {}, el('tr', {}, heads.map(h => el('th', {}, h)))), el('tbody', {}, rows.map(row => el('tr', {}, row.map(cell => el('td', {}, cell)))))));

async function home() {
  const { blocks, network } = await api('blocks');
  const sum = key => blocks.reduce((total, block) => total + block[key], 0);
  show(
    el('h1', {}, `${number(blocks.length)} blocks, read straight from disk`),
    el('p', { class: 'soft' }, `Every transaction was hashed again and every merkle root matches its header. Network: ${network}.`),
    figures([['transactions', number(sum('tx_count'))], ['of block data', (sum('size_bytes') / 1e6).toFixed(1) + ' MB'], ['paid in fees', blocks.some(b => b.total_fees_sats == null) ? 'unknown' : btc(sum('total_fees_sats'))]]),
    table(['Height', 'Transactions', 'Size', 'Fees', 'Average sat/vB', 'Time (UTC)'], blocks.map(b => [
      el('a', { href: '#/block/' + b.block_hash }, b.height == null ? short(b.block_hash) : number(b.height)),
      number(b.tx_count), (b.size_bytes / 1e6).toFixed(2) + ' MB', b.total_fees_sats == null ? '–' : btc(b.total_fees_sats),
      b.avg_fee_rate_sat_vb ?? '–', new Date(b.timestamp * 1000).toISOString().slice(0, 16).replace('T', ' ')])));
}

async function block(id) {
  const { block: b, transactions } = await api('block/' + encodeURIComponent(id));
  const rows = transactions.map((tx, position) => ({ ...tx, position, rate: tx.fee_sats == null ? null : tx.fee_sats / tx.vbytes }));
  const canvas = el('canvas', { role: 'img', 'aria-label': 'Fee rate of each transaction in block order' });
  const note = el('p', { class: 'soft' }, 'Each bar is a transaction, in block order. Wider bars take more space; taller bars paid a higher fee rate (log scale). Select one to open it.');
  const list = el('div');
  let page = 0, byRate = false;
  const PAGE = 25;
  function showRows() {
    const sorted = byRate ? [...rows].sort((x, y) => (y.rate ?? -1) - (x.rate ?? -1)) : rows;
    const last = Math.max(0, Math.ceil(rows.length / PAGE) - 1);
    const move = step => { page = Math.min(last, Math.max(0, page + step)); showRows(); };
    list.replaceChildren(
      table(['Transaction', 'Position', 'Inputs', 'Outputs', 'Value', 'vBytes', 'sat/vB'], sorted.slice(page * PAGE, (page + 1) * PAGE).map(tx => [
        txLink(tx.txid), number(tx.position), number(tx.inputs), number(tx.outputs), btc(tx.output_sats), number(tx.vbytes), tx.rate == null ? '–' : tx.rate.toFixed(1)])),
      el('div', { class: 'pages' }, el('button', { class: 'quiet', onclick: () => move(-1) }, 'Previous'), `Page ${page + 1} of ${last + 1}`, el('button', { class: 'quiet', onclick: () => move(1) }, 'Next'),
        el('button', { class: 'quiet', onclick: () => { byRate = !byRate; page = 0; showRows(); } }, byRate ? 'Sort by position' : 'Sort by fee rate')));
  }
  const types = Object.entries(b.output_types).sort((x, y) => y[1] - x[1]);
  const most = types[0][1];
  show(
    el('h1', {}, b.height == null ? 'Block' : `Block ${number(b.height)}`),
    el('p', { class: 'mono soft' }, b.block_hash),
    figures([['transactions', number(b.tx_count)], ['of 4,000,000 weight used', (b.weight / 4e4).toFixed(1) + '%'], ['in fees', b.total_fees_sats == null ? 'unknown' : btc(b.total_fees_sats)], ['paid to the miner', btc(b.reward_sats)]]),
    el('h2', {}, 'What each transaction paid'), canvas, note,
    el('h2', {}, 'What kinds of coins it created'),
    ...types.map(([type, n]) => el('div', { class: 'bar' }, el('span', {}, TYPES[type]), el('i', { style: `width:${Math.max(.3, n / most * 100)}%` }), el('span', {}, number(n)))),
    el('h2', {}, 'Transactions'), list);
  showRows();
  skyline(canvas, rows.filter(tx => tx.rate != null), note);
}

function skyline(canvas, txs, note) {
  const total = txs.reduce((sum, tx) => sum + tx.vbytes, 0);
  const top = Math.log10(1 + Math.max(1, ...txs.map(tx => tx.rate)));
  const edges = [];
  txs.reduce((at, tx) => (edges.push(at), at + tx.vbytes), 0);
  function draw() {
    const ratio = devicePixelRatio, width = canvas.width = canvas.clientWidth * ratio, height = canvas.height = canvas.clientHeight * ratio;
    const pen = canvas.getContext('2d');
    const [ink, soft] = ['--accent', '--soft'].map(name => { canvas.style.color = `var(${name})`; return getComputedStyle(canvas).color; });
    pen.fillStyle = ink;
    txs.forEach((tx, i) => {
      const tall = Math.log10(1 + tx.rate) / top * (height - 20 * ratio);
      pen.fillRect(edges[i] / total * width, height - tall, Math.max(.6, tx.vbytes / total * width - .3), tall);
    });
    pen.fillStyle = soft; pen.font = `${13 * ratio}px system-ui`;
    pen.fillText(`highest ${(10 ** top - 1).toFixed(0)} sat/vB`, 4, 13 * ratio);
  }
  const pick = event => {
    const x = (event.clientX - canvas.getBoundingClientRect().left) / canvas.clientWidth * total;
    let i = edges.findIndex(edge => edge > x);
    return txs[(i < 0 ? edges.length : i) - 1];
  };
  canvas.addEventListener('mousemove', event => { const tx = pick(event); if (tx) note.textContent = `${short(tx.txid)}: ${number(tx.fee_sats)} sats for ${number(tx.vbytes)} vB, ${tx.rate.toFixed(1)} sat/vB`; });
  canvas.addEventListener('click', event => { const tx = pick(event); if (tx) location.hash = '#/tx/' + tx.txid; });
  new ResizeObserver(draw).observe(canvas);
}

// Inputs on the left, outputs and the fee on the right, scaled by value.
function flow(tx) {
  const NS = 'http://www.w3.org/2000/svg', W = 1000, LIMIT = 8, TALL = 260;
  const shape = (tag, props, text) => { const n = document.createElementNS(NS, tag); for (const k in props) n.setAttribute(k, props[k]); if (text) n.textContent = text; return n; };
  const fold = items => items.length <= LIMIT ? items : [...items.slice(0, LIMIT - 1), { name: `${number(items.length - LIMIT + 1)} more`, sats: items.slice(LIMIT - 1).reduce((s, i) => s + i.sats, 0), color: items[0].color }];
  const left = fold(tx.vin.map(i => ({ name: tx.coinbase ? 'New coins and fees' : i.address ?? TYPES[i.script_type] ?? 'Coin', sats: tx.coinbase ? tx.total_output_sats : i.value_sats ?? 0, color: 'source' })));
  const right = fold(tx.vout.map(o => ({ name: o.address ?? o.script_hint ?? TYPES[o.script_type], sats: o.value_sats, color: 'lock' })));
  if (tx.fee_sats) right.push({ name: 'Fee to the miner', sats: tx.fee_sats, color: 'amount' });
  const known = tx.coinbase || tx.total_input_sats != null, total = Math.max(1, right.reduce((s, r) => s + r.sats, 0));
  const height = Math.max(left.length, right.length) * 44 + TALL;
  const svg = shape('svg', { viewBox: `0 0 ${W} ${height}`, role: 'img', 'aria-label': 'Value flowing from inputs to outputs' });
  const column = (items, side) => {
    const gap = (height - TALL) / items.length, sizes = items.map(i => known || side ? i.sats / total * TALL : TALL / items.length);
    let y = gap / 2, mid = (height - TALL) / 2;
    items.forEach((item, n) => {
      const h = Math.max(2, sizes[n]), from = side ? W - 300 : 300, to = W / 2;
      svg.append(shape('path', { d: `M${from} ${y}C${(from + to) / 2} ${y} ${(from + to) / 2} ${mid} ${to} ${mid}V${mid + h}C${(from + to) / 2} ${mid + h} ${(from + to) / 2} ${y + h} ${from} ${y + h}Z`, style: `fill:var(--${item.color})` }));
      const x = side ? W - 288 : 288, anchor = side ? 'start' : 'end';
      svg.append(shape('text', { x, y: y + h / 2 - 3, 'text-anchor': anchor }, short(item.name)), shape('text', { x, y: y + h / 2 + 15, 'text-anchor': anchor, style: 'fill:var(--soft)' }, known || side ? btc(item.sats) : 'value unknown'));
      y += h + gap; mid += sizes[n];
    });
  };
  column(left, 0); column(right, 1);
  return el('div', { class: 'scroll' }, svg);
}

function xray(raw, spans) {
  const detail = el('div', {}, el('p', { class: 'soft' }, 'Select any colour to see what those bytes mean.'));
  const bytes = el('div', { class: 'bytes', tabindex: 0 });
  const LONG = 400;
  let on;
  for (const span of spans) {
    const text = raw.slice(span.start * 2, span.end * 2);
    const piece = el('span', { style: `background:var(--${span.group})`, title: span.label }, text.length > LONG ? text.slice(0, LONG) + '…' : text);
    const select = () => {
      on?.classList.remove('on'); (on = piece).classList.add('on');
      const size = span.end - span.start;
      detail.replaceChildren(el('h3', {}, span.label), el('p', {}, span.meaning), el('p', { class: 'soft' }, `Bytes ${number(span.start)} to ${number(span.end - 1)}, ${number(size)} ${size === 1 ? 'byte' : 'bytes'}`), el('p', { class: 'mono' }, text.length > 1200 ? text.slice(0, 1200) + '…' : text));
    };
    piece.addEventListener('click', select); piece.addEventListener('mouseenter', select);
    bytes.append(piece);
  }
  const used = new Set(spans.map(span => span.group));
  return [el('div', { class: 'key' }, Object.entries(GROUPS).filter(([g]) => used.has(g)).map(([g, name]) => el('span', {}, el('i', { style: `background:var(--${g})` }), name))), el('div', { class: 'xray' }, bytes, detail)];
}

const show = (...nodes) => view.replaceChildren(...nodes.flat().filter(node => node != null));
const facts = pairs => el('dl', {}, pairs.filter(([, value]) => value != null && value !== '').flatMap(([name, value]) => [el('dt', {}, name), el('dd', { class: 'mono' }, value)]));

function showTx({ tx, raw, xray: spans, block: b, source_in_file }) {
  const SHOWN = 50;
  const lock = { blocks: n => `${number(n)} blocks`, time: n => `${number(n)} seconds` };
  const save = tx.segwit_savings;
  show(
    el('h1', {}, tx.coinbase ? 'Miner reward' : 'Transaction'),
    el('p', { class: 'mono soft' }, tx.txid),
    b ? el('p', {}, 'In ', el('a', { href: '#/block/' + b.block_hash }, `block ${b.height == null ? short(b.block_hash) : number(b.height)}`)) : null,
    el('div', { class: 'story' }, tx.story.map(line => el('p', {}, line))),
    tx.warnings.length ? el('div', { class: 'flags' }, tx.warnings.map(w => el('span', {}, WARNINGS[w]))) : null,
    figures([['sent', btc(tx.total_output_sats)], ['fee', tx.coinbase ? 'none' : tx.fee_sats == null ? 'unknown' : number(tx.fee_sats) + ' sats'], ['sat/vB', tx.fee_rate_sat_vb ?? '–'], ['virtual bytes', number(tx.vbytes)]].map(([a, v]) => [a, String(v)])),
    el('h2', {}, 'Where the money went'), flow(tx),
    el('h2', {}, 'Every byte, explained'), ...xray(raw, spans),
    save ? el('h2', {}, `Saved ${save.savings_pct}% by using SegWit`) : null,
    save ? el('div', { class: 'bar' }, el('span', {}, 'Actual'), el('i', { style: `width:${save.weight_actual / save.weight_if_legacy * 100}%` }), el('span', {}, number(save.weight_actual))) : null,
    save ? el('div', { class: 'bar' }, el('span', {}, 'Older format'), el('i', { style: 'width:100%;background:var(--header)' }), el('span', {}, number(save.weight_if_legacy))) : null,
    el('h2', {}, `Inputs (${number(tx.vin.length)})`),
    ...tx.vin.slice(0, SHOWN).map((i, n) => el('details', {}, el('summary', {}, el('span', { class: 'mono' }, short(i.address ?? TYPES[i.script_type] ?? i.txid)), el('span', {}, i.value_sats == null ? '' : btc(i.value_sats))),
      facts([['Type', TYPES[i.script_type]], ['Address', i.address], ['Comes from', tx.coinbase ? null : source_in_file[n] ? el('a', { href: '#/tx/' + i.txid }, `${i.txid}:${i.vout}`) : `${i.txid}:${i.vout}`], ['Must wait', i.relative_timelock.value ? lock[i.relative_timelock.type](i.relative_timelock.value) : null], ['Script', i.script_asm], ['Revealed script', i.witness_script_asm], ['Witness', i.witness.map((w, k) => el('div', {}, `${k}: ${w || '(empty)'}`)).length ? el('div', {}, i.witness.map((w, k) => el('div', {}, `${k}: ${w || '(empty)'}`))) : null], ['Sequence', '0x' + i.sequence.toString(16)]]))),
    tx.vin.length > SHOWN ? el('p', { class: 'soft' }, `Showing the first ${SHOWN}.`) : null,
    el('h2', {}, `Outputs (${number(tx.vout.length)})`),
    ...tx.vout.slice(0, SHOWN).map(o => el('details', {}, el('summary', {}, el('span', { class: 'mono' }, short(o.address ?? o.script_hint ?? TYPES[o.script_type])), el('span', {}, btc(o.value_sats))),
      facts([['Type', TYPES[o.script_type]], ['Detail', o.script_hint], ['Address', o.address], ['Script', o.script_asm], ['Stored text', o.op_return?.data_utf8], ['Stored data', o.op_return?.data_hex], ['Protocol', o.op_return && o.op_return.protocol !== 'unknown' ? o.op_return.protocol : null]]))),
    tx.vout.length > SHOWN ? el('p', { class: 'soft' }, `Showing the first ${SHOWN}.`) : null);
}

function paste() {
  const box = el('textarea', { id: 'raw', rows: 10, class: 'mono', spellcheck: 'false' });
  const result = el('div');
  show(el('h1', {}, 'Paste a transaction'),
    el('p', {}, 'Paste raw hex, or JSON with raw_tx and prevouts. Hex alone works too, but fees stay unknown, because a transaction does not say how much its inputs are worth.'),
    el('label', { for: 'raw' }, 'Transaction'), box,
    el('p', {}, el('button', { onclick: async () => { try { showTx(await api('analyze', { method: 'POST', body: box.value })); } catch (error) { result.replaceChildren(el('p', { class: 'error' }, error.message)); } } }, 'Explain it')), result);
}

async function route() {
  const [, page, id] = location.hash.split('/');
  scrollTo(0, 0);
  try {
    if (page === 'block') await block(id);
    else if (page === 'tx') showTx(await api('tx/' + encodeURIComponent(id)));
    else if (page === 'paste') paste();
    else await home();
  } catch (error) { show(el('p', { class: 'error' }, error.message)); }
}
document.querySelector('#search').addEventListener('submit', async event => {
  event.preventDefault();
  const query = document.querySelector('#query').value.trim().replaceAll(',', '');
  if (!query) return;
  // Block hashes and transaction IDs look alike, so try the block first.
  const isBlock = await api('block/' + encodeURIComponent(query)).then(() => true, () => false);
  location.hash = `#/${isBlock ? 'block' : 'tx'}/${query}`;
});
addEventListener('hashchange', route);
route();
