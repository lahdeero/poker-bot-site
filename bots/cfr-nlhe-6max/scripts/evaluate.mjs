// Evaluate a completed Admin BFF match for the CFR adapter: legal rate, latency, VPIP/PFR, EV.
import fs from 'node:fs';

const url = process.env.EVAL_WS_URL || process.env.SMOKE_WS_URL || 'ws://127.0.0.1:18084/ws';
const hands = Number(process.env.EVAL_HANDS || '20');
const botIds = (process.env.EVAL_BOT_IDS || 'cfr-a,agg-1').split(',');
const initialStack = process.env.EVAL_INITIAL_STACK || '2000';
const smallBlind = process.env.EVAL_SMALL_BLIND || '50';
const bigBlind = process.env.EVAL_BIG_BLIND || '100';
const seed = process.env.EVAL_SEED || '42';
const cfrPlayerId = process.env.EVAL_PLAYER_ID || '301';
const logPath = process.env.EVAL_BFF_LOG || '';
const outPath = process.env.EVAL_OUT || '';
const ws = new WebSocket(url);
let nextId = 1;
let finished = false;
const pending = new Map();

function request(type, payload) {
  return new Promise((resolve, reject) => {
    const id = `eval-${nextId++}`;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ protocol_version: 1, request_id: id, type, payload }));
    setTimeout(() => {
      if (pending.has(id)) {
        pending.delete(id);
        reject(new Error(`timeout waiting for ${type}`));
      }
    }, 60000);
  });
}

function fail(error) {
  if (finished) return;
  finished = true;
  console.error('EVAL ERROR', error);
  process.exit(1);
}

ws.addEventListener('message', event => {
  const message = JSON.parse(event.data);
  if (message.type !== 'response' && message.type !== 'error') return;
  const entry = pending.get(message.request_id);
  if (!entry) return;
  pending.delete(message.request_id);
  if (message.type === 'error') entry.reject(new Error(JSON.stringify(message.error)));
  else entry.resolve(message.body);
});
ws.addEventListener('error', event => fail(event));

function percentile(values, fraction) {
  if (!values.length) return null;
  const sorted = [...values].sort((a, b) => a - b);
  const index = Math.min(sorted.length - 1, Math.max(0, Math.ceil(fraction * sorted.length) - 1));
  return sorted[index];
}

async function run() {
  const bots = await request('bots.list', {});
  const created = await request('matches.create', {
    bot_ids: botIds,
    hands,
    games: 1,
    initial_stack: initialStack,
    small_blind: smallBlind,
    big_blind: bigBlind,
    seed,
  });
  const gameId = created.game_ids[0];
  const deadline = Date.now() + Number(process.env.EVAL_TIMEOUT_MS || '600000');
  let snapshot = null;
  while (Date.now() < deadline) {
    snapshot = await request('games.get', { game_id: gameId, hand_limit: 100 });
    const status = snapshot.game.status;
    if (status === 'completed' || status === 'failed' || status === 'stopped') break;
    await new Promise(resolve => setTimeout(resolve, 250));
  }
  if (!snapshot) throw new Error('no game snapshot');
  await new Promise(resolve => setTimeout(resolve, 600));

  let vpipHands = 0;
  let pfrHands = 0;
  let cfrActions = 0;
  let actionKinds = {};
  for (const hand of snapshot.hands) {
    let street = 'preflop';
    const contributions = new Map();
    let vpip = false;
    let pfr = false;
    for (const event of hand.events || []) {
      if (event.type === 'street_advanced') {
        if (event.street && event.street !== street) street = event.street;
        continue;
      }
      if (event.type === 'blind_posted') {
        contributions.set(event.player_id, (contributions.get(event.player_id) || 0n) + BigInt(event.amount));
        continue;
      }
      if (event.type !== 'action') continue;
      const paid = BigInt(event.paid || '0');
      if (street === 'preflop' && event.player_id === cfrPlayerId) {
        const own = contributions.get(event.player_id) || 0n;
        const current = [...contributions.values()].reduce((a, b) => (a > b ? a : b), 0n);
        const toCall = current > own ? current - own : 0n;
        if (['call', 'bet', 'raise_to', 'all_in'].includes(event.action)) vpip = true;
        if (['bet', 'raise_to'].includes(event.action) || (event.action === 'all_in' && paid > toCall)) pfr = true;
      }
      contributions.set(event.player_id, (contributions.get(event.player_id) || 0n) + paid);
      if (event.player_id === cfrPlayerId) {
        cfrActions += 1;
        actionKinds[event.action] = (actionKinds[event.action] || 0) + 1;
      }
    }
    if (vpip) vpipHands += 1;
    if (pfr) pfrHands += 1;
  }

  let debugRecords = [];
  if (logPath && fs.existsSync(logPath)) {
    for (const line of fs.readFileSync(logPath, 'utf8').split(/\r?\n/)) {
      const marker = line.indexOf('cfr-adapter: {');
      if (marker < 0) continue;
      const start = line.indexOf('{', marker);
      const end = line.lastIndexOf('}');
      if (start < 0 || end < start) continue;
      try {
        const record = JSON.parse(line.slice(start, end + 1));
        if (record && record.request_id) debugRecords.push(record);
      } catch (_) {
        // ignore malformed diagnostics for the benchmark
      }
    }
  }
  const latencies = debugRecords.map(record => Number(record.elapsed_ms)).filter(Number.isFinite);
  const completed = snapshot.game.status === 'completed' && snapshot.game.completed_hands === hands;
  const legalDecisions = completed ? cfrActions : 0;
  const participant = snapshot.participants.find(player => player.player_id === cfrPlayerId);
  const delta = participant
    ? BigInt(participant.chip_delta || (BigInt(participant.final_stack || '0') - BigInt(participant.starting_stack || '0')))
    : 0n;
  const deltaNumber = Number(delta);
  const bb = Number(bigBlind);
  const sampleHands = snapshot.hands.length;
  const trained = debugRecords.filter(record => record.trained === true).length;
  const inPreset = debugRecords.filter(record => record.in_preset_stack === true).length;
  const fallbackReasons = {};
  for (const record of debugRecords) {
    if (record.fallback_reason) fallbackReasons[record.fallback_reason] = (fallbackReasons[record.fallback_reason] || 0) + 1;
  }
  const result = {
    game_id: gameId,
    status: snapshot.game.status,
    failure: snapshot.game.failure || null,
    preset: {
      model: debugRecords[0]?.preset || process.env.CFR_MODEL || null,
      backend: debugRecords[0]?.backend || null,
      players: botIds.length,
      initial_stack: initialStack,
      small_blind: smallBlind,
      big_blind: bigBlind,
      seed,
    },
    sample_size: {
      hands_requested: hands,
      hands_completed: snapshot.game.completed_hands,
      hands_recorded: sampleHands,
      cfr_decisions: cfrActions,
      adapter_logged_decisions: debugRecords.length,
    },
    legal_action_rate: completed && cfrActions > 0 ? 1 : 0,
    accepted_cfr_actions: legalDecisions,
    cfr_action_counts: actionKinds,
    latency_ms: {
      p50: percentile(latencies, 0.50),
      p95: percentile(latencies, 0.95),
      max: latencies.length ? Math.max(...latencies) : null,
      samples: latencies.length,
    },
    policy: {
      trained_decisions: trained,
      trained_rate: debugRecords.length ? trained / debugRecords.length : null,
      in_preset_stack_rate: debugRecords.length ? inPreset / debugRecords.length : null,
      fallback_reasons: fallbackReasons,
    },
    vpip_pct: sampleHands ? (100 * vpipHands) / sampleHands : null,
    pfr_pct: sampleHands ? (100 * pfrHands) / sampleHands : null,
    ev: {
      chip_delta: deltaNumber,
      chips_per_hand: sampleHands ? deltaNumber / sampleHands : null,
      bb_per_100: sampleHands ? (deltaNumber / sampleHands / bb) * 100 : null,
    },
  };
  const text = JSON.stringify(result, null, 2);
  if (outPath) fs.writeFileSync(outPath, text + '\n');
  console.log(text);
  finished = true;
  ws.close();
  process.exit(completed ? 0 : 2);
}

ws.addEventListener('open', () => run().catch(fail));
