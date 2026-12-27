// Admin BFF WebSocket smoke match used by smoke-bff.sh.
// Requires a runtime with the standard WebSocket global (Node.js 22+).
const url = process.env.SMOKE_WS_URL || 'ws://127.0.0.1:18084/ws';
const hands = Number(process.env.SMOKE_HANDS || '2');
const initialStack = process.env.SMOKE_INITIAL_STACK || '10000';
const smallBlind = process.env.SMOKE_SMALL_BLIND || '50';
const bigBlind = process.env.SMOKE_BIG_BLIND || '100';
const botIds = (process.env.SMOKE_BOT_IDS || 'noregrets-a,cs-1,cs-2,cs-3,cs-4,cs-5').split(',');
const ws = new WebSocket(url);
let nextId = 1;
let finished = false;
const pending = new Map();

function request(type, payload) {
  return new Promise((resolve, reject) => {
    const id = `smoke-${nextId++}`;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ protocol_version: 1, request_id: id, type, payload }));
    setTimeout(() => {
      if (pending.has(id)) {
        pending.delete(id);
        reject(new Error(`timeout waiting for ${type}`));
      }
    }, 30000);
  });
}

function fail(error) {
  if (finished) return;
  finished = true;
  console.error('SMOKE ERROR', error);
  process.exit(1);
}

ws.addEventListener('message', event => {
  const message = JSON.parse(event.data);
  if (message.type !== 'response' && message.type !== 'error') return;
  const entry = pending.get(message.request_id);
  if (!entry) return;
  pending.delete(message.request_id);
  if (message.type === 'error') {
    entry.reject(new Error(JSON.stringify(message.error)));
  } else {
    entry.resolve(message.body);
  }
});

ws.addEventListener('error', event => fail(event));
ws.addEventListener('open', async () => {
  try {
    const bots = await request('bots.list', {});
    console.log('registered bots:', bots.bots.map(bot => `${bot.id}:${bot.name}`).join(', '));
    const created = await request('matches.create', {
      bot_ids: botIds,
      hands,
      games: 1,
      initial_stack: initialStack,
      small_blind: smallBlind,
      big_blind: bigBlind,
      seed: '42',
    });
    console.log('created match:', created.match_id, 'game:', created.game_ids[0]);
    const gameId = created.game_ids[0];
    const deadline = Date.now() + Number(process.env.SMOKE_TIMEOUT_MS || '300000');
    let snapshot = null;
    while (Date.now() < deadline) {
      snapshot = await request('games.get', { game_id: gameId, hand_limit: 100 });
      const status = snapshot.game.status;
      if (status === 'completed' || status === 'failed' || status === 'stopped') break;
      await new Promise(resolve => setTimeout(resolve, 250));
    }
    if (!snapshot) throw new Error('no snapshot');
    console.log(
      'game status:', snapshot.game.status,
      'completed_hands:', snapshot.game.completed_hands,
      'requested_hands:', snapshot.game.requested_hands,
      'failure:', snapshot.game.failure,
      'stop_reason:', snapshot.game.stop_reason,
    );
    console.log('participants:', snapshot.participants
      .map(player => `${player.name}(seat ${player.seat}, final ${player.final_stack})`)
      .join('; '));
    console.log('hands recorded:', snapshot.hands.length);
    const ok = snapshot.game.status === 'completed' &&
      snapshot.game.completed_hands === hands &&
      snapshot.hands.length === hands;
    finished = true;
    ws.close();
    process.exit(ok ? 0 : 2);
  } catch (error) {
    fail(error);
  }
});
