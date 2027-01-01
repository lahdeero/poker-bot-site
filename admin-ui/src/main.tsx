import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { createRoot } from "react-dom/client";
import { BrowserRouter, Link, Navigate, Route, Routes, useNavigate, useParams } from "react-router-dom";
import { UNLIMITED_HANDS, type Bot, type GameRow, type MatchPlayer, type MatchRow } from "./api";
import { BotAvatar } from "./components/BotAvatar";
import { BotPicker } from "./components/BotPicker";
import { BotsPage } from "./bots/BotsPage";
import { ErrorBox, Shell, Status, statusLabel, time } from "./components/Layout";
import { useAdminSocket } from "./hooks/useAdminSocket";
import { PlayPage } from "./play/PlayPage";
import { PlaySetupPage } from "./play/PlaySetupPage";
import { TournamentPage } from "./tournaments/TournamentPage";
import { TournamentsPage } from "./tournaments/TournamentsPage";
import { GameViewerPage } from "./viewer/GameViewer";
import { MatchHandsPage } from "./viewer/MatchHands";
import "./style.css";

function gameRowStatusLabel(status: string) { return status === "failed" ? "FAILURE" : status === "stopped" ? "STOPPED" : "FINISHED"; }
function gameWinnerLabel(game: GameRow) { if (game.winners.length) return game.winners.map(winner => winner.name).join(" & "); if (game.status === "failed") return "—"; if (game.status === "completed" || game.status === "stopped") return "No winner"; return "Pending"; }
type MatchStanding = MatchPlayer & { wins: number };
function matchStandings(match: Pick<MatchRow, "players" | "games">): MatchStanding[] { const counts = new Map<string, MatchStanding>(); for (const player of match.players ?? []) counts.set(player.player_id, { ...player, wins: 0 }); for (const game of match.games) for (const winner of game.winners) { const entry = counts.get(winner.player_id) ?? { ...winner, wins: 0 }; entry.name = winner.name; entry.wins += 1; counts.set(winner.player_id, entry); } return [...counts.values()].sort((a, b) => b.wins - a.wins || a.name.localeCompare(b.name) || a.player_id.localeCompare(b.player_id)); }
function MatchPlayers({ players, bots }: { players: MatchStanding[]; bots: Record<string, Bot> }) {
  if (!players.length) return <span className="match-players-empty quiet">No players yet</span>;
  const topWins = players[0].wins;
  return <div className="match-players">{players.map(player => <span className={`match-player${topWins > 0 && player.wins === topWins ? " match-player-winner" : ""}`} data-player-id={player.player_id} data-wins={player.wins} key={player.player_id}><BotAvatar playerId={player.player_id} name={player.name} bots={bots} size={24}/><span className="match-player-name"><strong>{player.name}</strong><small>{player.wins} {player.wins === 1 ? "WIN" : "WINS"}</small></span></span>)}</div>;
}
function GameListRow({ game, bots }: { game: GameRow; bots: Record<string, Bot> }) {
  const unlimited = game.requested_hands === UNLIMITED_HANDS;
  return <Link className="game-row" to={`/games/${game.game_id}`}><div className="game-id"><span className="id-label">GAME</span><strong>#{game.game_id}</strong><small>{time(game.created_at)}</small></div><div className="game-progress"><div className="progress-label"><span>HAND PROGRESS</span><span>{game.completed_hands}{unlimited ? " · open-ended" : ` / ${game.requested_hands}`}</span></div><div className="progress-track"><span style={{width:`${!unlimited && game.requested_hands ? Math.min(100, game.completed_hands/game.requested_hands*100) : 0}%`}}/></div></div><div className="game-winner"><span className="id-label">WINNER</span><div className="winner-line">{game.winners.length > 0 && <span className="winner-avatars">{game.winners.map(winner => <BotAvatar key={winner.player_id} playerId={winner.player_id} name={winner.name} bots={bots} size={20} showBadge={false}/>)}</span>}<strong>{gameWinnerLabel(game)}</strong></div></div><div className="game-finished"><span className="id-label">{gameRowStatusLabel(game.status)}</span><small>{game.stop_reason ? statusLabel(game.stop_reason) : time(game.finished_at)}</small></div><Status value={game.status}/><span className="row-arrow">↗</span></Link>;
}

function MatchResults({ games, players, bots }: { games: GameRow[]; players: MatchPlayer[]; bots: Record<string, Bot> }) {
  const standings = matchStandings({ players, games });
  const decided = games.filter(game => game.winners.length > 0).length;
  const maxWins = Math.max(1, standings[0]?.wins ?? 0);
  return <section className="panel match-results" aria-label="Match results overview"><div className="section-heading"><div><div className="eyebrow">RESULTS OVERVIEW</div><h2>Who won</h2></div><span className="quiet">{decided} of {games.length} {games.length === 1 ? "game" : "games"} decided</span></div>{standings.length ? <div className="results-list">{standings.map((entry, index) => <div className="result-row" key={entry.player_id} data-player-id={entry.player_id}><span className="result-rank">{String(index + 1).padStart(2, "0")}</span><BotAvatar playerId={entry.player_id} name={entry.name} bots={bots} size={32}/><span className="result-player"><strong>{entry.name}</strong><small>PLAYER {entry.player_id}</small></span><div className="result-bar"><span style={{width:`${entry.wins / maxWins * 100}%`}}/></div><span className="result-wins"><strong>{entry.wins}</strong><small>{entry.wins === 1 ? "GAME WON" : "GAMES WON"}</small></span></div>)}</div> : <div className="empty compact"><h3>No players yet</h3><p>Players and their game wins will appear here once the match has players.</p></div>}</section>;
}

function MatchesPage() {
  const { socket } = useAdminSocket();
  const [matches, setMatches] = useState<MatchRow[]>([]); const [status, setStatus] = useState(""); const [offset, setOffset] = useState(0); const [next, setNext] = useState<number | null>(null); const [loading, setLoading] = useState(true); const [error, setError] = useState(""); const [bots, setBots] = useState<Record<string, Bot>>({});
  const query = useRef({ status: "", offset: 0 }); const request = useRef(0);
  const refresh = async (target = query.current.offset, filter = query.current.status, showLoading = false) => {
    if (!socket) return;
    const current = ++request.current; query.current = { status: filter, offset: target };
    if (showLoading) setLoading(true);
    setError("");
    try {
      const body = await socket.request<{ matches: MatchRow[]; next_offset: number | null }>("matches.list", { limit: 25, offset: target, ...(filter ? { status: filter } : {}) });
      if (current !== request.current) return;
      setMatches(body.matches); setNext(body.next_offset); setOffset(target);
    } catch (e) {
      if (current !== request.current) return;
      setError(e instanceof Error ? e.message : "Unable to load matches");
    } finally {
      if (current === request.current) setLoading(false);
    }
  };
  useEffect(() => { if (!socket) return; let active = true; void socket.request<{ bots: Bot[] }>("bots.list").then(body => { if (active) setBots(Object.fromEntries(body.bots.map(bot => [bot.player_id, bot]))); }).catch(() => undefined); return () => { active = false; }; }, [socket]);
  useEffect(() => { if (!socket) return; void refresh(0, status, true); const off = socket.onEvent(message => { if (message.type === "games.changed") void refresh(); }); const timer = window.setInterval(() => { if (document.visibilityState === "visible") void refresh(); }, 30_000); return () => { off(); window.clearInterval(timer); }; }, [socket, status]);
  const selectStatus = (value: string) => { setOffset(0); query.current = { status: value, offset: 0 }; if (value === status) void refresh(0, value, true); else setStatus(value); };
  return <Shell><section className="page-heading"><div><div className="eyebrow">CONTROL ROOM / MATCH ARCHIVE</div><h1>Matches <span className="heading-count">{matches.length.toString().padStart(2,"0")}</span></h1><p>Browse matches, inspect hands, and start a new table.</p></div><div className="page-heading-actions"><Link className="button secondary" to="/play">Play with bots</Link><Link className="button primary" to="/games/new">＋ Start a match</Link></div></section>
    <ErrorBox message={error}/><section className="toolbar"><div className="filter-tabs" aria-label="Filter matches"><button className={!status ? "active" : ""} onClick={() => selectStatus("")}>All matches</button>{["running","completed","failed","queued","stopped"].map(item=><button key={item} className={status===item?"active":""} onClick={()=>selectStatus(item)}>{statusLabel(item)}</button>)}</div><span className="quiet">Newest first · 25 per page</span></section>
    {loading ? <div className="loading"><span className="spinner"/>Loading matches…</div> : matches.length ? <><div className="game-list">{matches.map(match=>{const games=match.games;const completed=games.filter(game=>game.status==="completed").length;const key=match.match_id;const to=`/matches/${match.match_id}`;const players=matchStandings(match);return <Link className="match-row" to={to} key={key}><div className="game-id"><span className="id-label">MATCH</span><strong>#{match.match_id}</strong><small>{time(match.created_at)}</small></div><div className="game-progress"><div className="progress-label"><span>GAMES COMPLETE</span><span>{completed} / {games.length}</span></div><div className="progress-track"><span style={{width:`${games.length?completed/games.length*100:0}%`}}/></div></div><div className="match-players-cell"><span className="id-label">PLAYERS</span><MatchPlayers players={players} bots={bots}/></div><div className="game-finished"><span className="id-label">{match.status === "failed" ? "FAILURE" : match.status === "stopped" ? "STOPPED" : "FINISHED"}</span><small>{time(match.finished_at)}</small></div><Status value={match.status}/><span className="match-games-count">{games.length} {games.length===1?"GAME":"GAMES"} ›</span></Link>;})}</div><div className="pagination"><button disabled={!offset} onClick={()=>void refresh(Math.max(0,offset-25))}>← Newer</button><span>Page {Math.floor(offset/25)+1}</span><button disabled={next===null} onClick={()=>next!==null&&void refresh(next)}>Older →</button></div></> : <div className="empty"><span className="empty-icon">♣</span><h2>{status ? `No ${statusLabel(status)} matches` : "The tables are quiet"}</h2><p>{status ? "Try a different status filter." : "Start a match to create your first match record."}</p><Link className="button secondary" to="/games/new">Set up a match</Link></div>}
  </Shell>;
}

function useMatch(matchId: string | undefined) {
  const { socket } = useAdminSocket();
  const [match, setMatch] = useState<MatchRow>(); const [loading, setLoading] = useState(true); const [error, setError] = useState(""); const [bots, setBots] = useState<Record<string, Bot>>({});
  useEffect(() => { if (!socket || !matchId) return; let active = true; const load = async () => { try { const body = await socket.request<{ match: MatchRow }>("matches.get", { match_id: matchId }); if (active) { setMatch(body.match); setError(""); } } catch (e) { if (active) setError(e instanceof Error ? e.message : "Unable to load match"); } finally { if (active) setLoading(false); } }; void load(); void socket.request<{bots: Bot[]}>("bots.list").then(body => { if (active) setBots(Object.fromEntries(body.bots.map(bot => [bot.player_id, bot]))); }).catch(() => undefined); const off = socket.onEvent(message => { if (message.type === "games.changed") void load(); }); const timer = window.setInterval(() => { if (document.visibilityState === "visible") void load(); }, 15_000); return () => { active = false; off(); window.clearInterval(timer); }; }, [socket, matchId]);
  return { match, error, loading, bots };
}

function MatchPage() {
  const { matchId } = useParams(); const { match, error, loading, bots } = useMatch(matchId);
  if (loading) return <Shell><div className="loading page-loading"><span className="spinner"/>Loading match…</div></Shell>;
  if (error || !match) return <Shell><ErrorBox message={error || "Match not found"}/><Link to="/matches" className="text-link">← Back to matches</Link></Shell>;
  const completed = match.games.filter(game => game.status === "completed").length;
  const active = match.games.filter(game => game.status === "queued" || game.status === "running").length;
  const failed = match.games.filter(game => game.status === "failed").length;
  return <Shell><div className="breadcrumb"><Link to="/matches">MATCHES</Link><span>/</span><span>MATCH #{match.match_id}</span></div><section className="detail-heading"><div><div className="eyebrow">CONTROL ROOM / MATCH</div><h1>Match {match.match_id}</h1><p>Created {time(match.created_at)} {match.finished_at ? `· Finished ${time(match.finished_at)}` : ""}</p></div><div className="detail-heading-actions"><Link className="button secondary" to={`/matches/${match.match_id}/hands`}>View hands</Link><Status value={match.status}/></div></section><div className="metric-grid"><div className="metric"><span>GAMES COMPLETE</span><strong>{completed}<small> / {match.games.length}</small></strong></div><div className="metric"><span>REQUESTED GAMES</span><strong>{match.requested_games}</strong></div><div className="metric"><span>IN PROGRESS</span><strong>{active}</strong></div><div className="metric"><span>FAILED GAMES</span><strong>{failed}</strong></div></div><MatchResults games={match.games} players={match.players ?? []} bots={bots}/><section className="history-section"><div className="section-heading"><div><div className="eyebrow">MATCH RECORD</div><h2>Games</h2></div><span className="quiet">{match.games.length} {match.games.length === 1 ? "game" : "games"}</span></div>{match.games.length ? <div className="game-list">{match.games.map(game => <GameListRow game={game} bots={bots} key={game.game_id}/>)}</div> : <div className="empty compact"><h3>No games</h3><p>This match has no recorded games.</p></div>}</section></Shell>;
}

function NewGamePage() {
  const { socket } = useAdminSocket(); const navigate = useNavigate();
  const [bots, setBots] = useState<Bot[]>([]); const [selected, setSelected] = useState<string[]>([]); const [hands, setHands] = useState("10000"); const [matches, setMatches] = useState("10"); const [stack, setStack] = useState("100"); const [seed, setSeed] = useState(""); const [loading, setLoading] = useState(true); const [submitting, setSubmitting] = useState(false); const [error, setError] = useState("");
  useEffect(() => { if (!socket) return; void socket.request<{ bots: Bot[] }>("bots.list").then(body => setBots(body.bots)).catch(e => setError(e.message)).finally(() => setLoading(false)); }, [socket]);
  const addBot = (group: Bot[]) => { const available = group.find(bot => !selected.includes(bot.id)); if (available) setSelected(old => [...old, available.id]); };
  const removeBot = (group: Bot[]) => { const selectedId = [...group].reverse().find(bot => selected.includes(bot.id))?.id; if (selectedId) setSelected(old => old.filter(id => id !== selectedId)); };
  const submit = async (e: FormEvent) => { e.preventDefault(); setError(""); if (selected.length < 2) { setError("Choose at least two bots to start a match."); return; } if (!/^[1-9]\d*$/.test(hands) || Number(hands) > 100000) { setError("Max hands must be a whole number from 1 to 100000."); return; } if (!/^[1-9]\d*$/.test(matches) || Number(matches) > 100) { setError("Number of games must be a whole number from 1 to 100."); return; } if (!/^[1-9]\d*$/.test(stack) || BigInt(stack) * 2n > 9223372036854775807n) { setError("Big blinds must be a positive whole number that fits match storage."); return; } if (seed && !/^\d+$/.test(seed)) { setError("Seed must be an unsigned whole number."); return; } const firstSeed = seed ? BigInt(seed) : null; if (firstSeed !== null && firstSeed + BigInt(matches) - 1n > 9223372036854775807n) { setError("Seed is too large for the selected number of games."); return; } setSubmitting(true); try { const settings = { bot_ids: selected, hands: Number(hands), initial_stack: (BigInt(stack) * 2n).toString(), small_blind: "1", big_blind: "2", ...(firstSeed !== null ? { seed: firstSeed.toString() } : {}) }; const body = await socket!.request<{ match_id: string; game_ids: string[] }>("matches.create", { ...settings, games: Number(matches) }); if (Number(matches) === 1 && body.game_ids[0]) navigate(`/games/${body.game_ids[0]}`); else navigate("/matches"); } catch (e) { setError(e instanceof Error ? e.message : "Could not start match"); } finally { setSubmitting(false); } };
  return <Shell><div className="eyebrow">NEW MATCH / CONFIGURATION</div><div className="form-heading"><div><h1>Set the table<span className="brand-dot">.</span></h1><p>Choose your lineup and match parameters.</p></div><Link className="text-link" to="/matches">← Back to matches</Link></div><ErrorBox message={error}/>
    <form className="setup-layout" onSubmit={submit}><div className="setup-main"><section className="panel"><div className="panel-title"><span className="step">01</span><div><h2>Choose players</h2><p>Add two or more bot seats. You can use the same bot type more than once.</p></div><span className="selected-count">{selected.length} SELECTED</span></div>
      {loading ? <div className="loading"><span className="spinner"/>Loading registered bots…</div> : bots.length ? <BotPicker bots={bots} selected={selected} onAdd={addBot} onRemove={removeBot}/> : <div className="empty compact"><h3>No bots registered</h3><p>Configure ADMIN_BOT_REGISTRY in the Admin BFF.</p></div>}</section>
      <section className="panel"><div className="panel-title"><span className="step">02</span><div><h2>Match settings</h2><p>Set the hand limit and stack structure.</p></div></div><div className="settings-grid"><label>Max hands to play<input type="number" min="1" max="100000" value={hands} onChange={e => setHands(e.target.value)}/><small>Each game ends when one player remains or after 1–100,000 hands</small></label><label>Big blinds<input type="number" min="1" value={stack} onChange={e => setStack(e.target.value)}/><small>Starting stack in big blinds (blinds are 0.5 BB / 1 BB)</small></label><label>Number of games<input type="number" min="1" max="100" value={matches} onChange={e => setMatches(e.target.value)}/><small>Run between 1 and 100 games in this match</small></label><label className="seed-field">Seed <span className="optional">OPTIONAL</span><input inputMode="numeric" placeholder="Generated automatically" value={seed} onChange={e => setSeed(e.target.value)}/><small>Use a fixed seed to reproduce the first game.</small></label></div></section></div>
      <aside className="review-card"><div className="eyebrow">MATCH PREVIEW</div><h2>Ready to deal?</h2><p>Review your setup before the matches begin.</p><div className="review-line"><span>Players</span><strong>{selected.length}</strong></div><div className="review-line"><span>Max hands per game</span><strong>{hands || "—"}</strong></div><div className="review-line"><span>Number of games</span><strong>{matches || "—"}</strong></div><div className="review-line"><span>Big blinds</span><strong>{stack ? `${stack} BB` : "—"}</strong></div><div className="review-line"><span>Random seed</span><strong>{seed ? "Custom" : "Automatic"}</strong></div><button className="button primary full" disabled={submitting || loading || bots.length < 2}>{submitting ? <><span className="spinner dark"/>Starting…</> : `Start match with ${matches || ""} ${Number(matches) === 1 ? "game" : "games"} →`}</button><small className="safe-note">The match runs locally through your Admin BFF.</small></aside>
    </form></Shell>;
}

function HandRoute() { const { gameId, handNumber } = useParams(); return <GameRedirect gameId={gameId} handNumber={Number(handNumber)}/>; }
function GameRedirect({ gameId, handNumber }: { gameId?: string; handNumber: number }) { const navigate = useNavigate(); useEffect(() => { if (gameId) navigate(`/games/${gameId}?hand=${handNumber}`, { replace: true }); }, [gameId, handNumber, navigate]); return null; }

function App() { return <BrowserRouter><Routes><Route path="/" element={<MatchesPage/>}/><Route path="/matches" element={<MatchesPage/>}/><Route path="/bots" element={<BotsPage/>}/><Route path="/games" element={<Navigate to="/matches" replace/>}/><Route path="/matches/:matchId" element={<MatchPage/>}/><Route path="/matches/:matchId/hands" element={<MatchHandsPage/>}/><Route path="/games/new" element={<NewGamePage/>}/><Route path="/tournaments" element={<TournamentsPage/>}/><Route path="/tournaments/:tournamentId" element={<TournamentPage/>}/><Route path="/play" element={<PlaySetupPage/>}/><Route path="/play/:gameId" element={<PlayPage/>}/><Route path="/games/:gameId/hands/:handNumber" element={<HandRoute/>}/><Route path="/games/:gameId" element={<GameViewerPage/>}/><Route path="*" element={<MatchesPage/>}/></Routes></BrowserRouter>; }
createRoot(document.getElementById("root")!).render(<App/>);
