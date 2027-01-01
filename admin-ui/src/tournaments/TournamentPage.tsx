import { useEffect, useMemo, useState } from "react";
import { Link, useParams } from "react-router-dom";
import type { TournamentDetail, TournamentPairing } from "../api";
import { BotAvatar } from "../components/BotAvatar";
import { ErrorBox, Shell, Status, time } from "../components/Layout";
import { formatBigBlinds } from "../hand/timeline";
import { useAdminSocket } from "../hooks/useAdminSocket";

function formatPoints(value: number) {
  return Number.isInteger(value) ? String(value) : value.toFixed(1);
}

function formatTournamentType(value: string) {
  return value === "swiss" ? "Swiss" : value;
}

function formatNetChips(value: string, bigBlind: string) {
  const amount = BigInt(value || "0");
  const formatted = formatBigBlinds(amount < 0n ? -amount : amount, bigBlind);
  return `${amount > 0n ? "+" : amount < 0n ? "−" : ""}${formatted}`;
}

function groupPairings(pairings: TournamentPairing[]) {
  const groups = new Map<number, TournamentPairing[]>();
  for (const pairing of pairings) {
    const list = groups.get(pairing.round) ?? [];
    list.push(pairing);
    groups.set(pairing.round, list);
  }
  return [...groups.entries()].sort((left, right) => left[0] - right[0]);
}

export function TournamentPage() {
  const { tournamentId } = useParams();
  if (!tournamentId) return <Shell><ErrorBox message="Tournament not found."/><Link to="/tournaments" className="button primary">Tournaments</Link></Shell>;
  return <TournamentDetailPage key={tournamentId} tournamentId={tournamentId}/>;
}

function TournamentDetailPage({ tournamentId }: { tournamentId: string }) {
  const { socket } = useAdminSocket();
  const [tournament, setTournament] = useState<TournamentDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [retryToken, setRetryToken] = useState(0);

  const load = async () => {
    if (!socket) return;
    try {
      const body = await socket.request<{ tournament: TournamentDetail }>("tournaments.get", { tournament_id: tournamentId });
      setTournament(body.tournament);
      setError("");
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : "Unable to load tournament");
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (!socket) return;
    let active = true;
    const refresh = async () => {
      try {
        const body = await socket.request<{ tournament: TournamentDetail }>("tournaments.get", { tournament_id: tournamentId });
        if (!active) return;
        setTournament(body.tournament);
        setError("");
      } catch (caught) {
        if (!active) return;
        setError(caught instanceof Error ? caught.message : "Unable to load tournament");
      } finally {
        if (active) setLoading(false);
      }
    };
    void refresh();
    const off = socket.onEvent(message => {
      if (message.type === "connection.reconnected" || message.type === "tournaments.changed" || message.type === "games.changed") void refresh();
    });
    return () => { active = false; off(); };
  }, [socket, tournamentId, retryToken]);

  useEffect(() => {
    if (!socket) return;
    const active = tournament?.status === "queued" || tournament?.status === "running";
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, active ? 1_000 : 15_000);
    return () => window.clearInterval(timer);
  }, [socket, tournamentId, tournament?.status, retryToken]);

  const rounds = useMemo(() => groupPairings(tournament?.pairings ?? []), [tournament?.pairings]);

  if (loading && !tournament) {
    return <Shell><div className="loading page-loading"><span className="spinner"/>Loading tournament…</div></Shell>;
  }
  if (!tournament) {
    return <Shell>
      <div className="breadcrumb"><Link to="/tournaments">TOURNAMENTS</Link><span>/</span><span>TOURNAMENT #{tournamentId}</span></div>
      <ErrorBox message={error || "Tournament not found."}/>
      <div className="error-actions">
        <button type="button" className="button secondary" onClick={() => { setLoading(true); setRetryToken(value => value + 1); }}>Retry</button>
        <Link className="button secondary" to="/tournaments">Back to tournaments</Link>
      </div>
    </Shell>;
  }

  return <Shell>
    <div className="breadcrumb"><Link to="/tournaments">TOURNAMENTS</Link><span>/</span><span>TOURNAMENT #{tournament.tournament_id}</span></div>
    <section className="detail-heading">
      <div>
        <div className="eyebrow">CONTROL ROOM / TOURNAMENT</div>
        <h1>Tournament {tournament.tournament_id}</h1>
        <p>{formatTournamentType(tournament.format)} · Heads-up · Created {time(tournament.created_at)}{tournament.finished_at ? ` · Finished ${time(tournament.finished_at)}` : ""}</p>
      </div>
      <div className="detail-heading-actions">
        <Status value={tournament.status}/>
      </div>
    </section>
    {tournament.failure && <ErrorBox message={tournament.failure}/>}
    {error && <ErrorBox message={error}/>}
    <div className="metric-grid">
      <div className="metric"><span>ROUNDS COMPLETE</span><strong>{tournament.completed_rounds}<small> / {tournament.rounds}</small></strong></div>
      <div className="metric"><span>ENTRANTS</span><strong>{tournament.entrant_count}</strong></div>
      <div className="metric"><span>GAMES COMPLETE</span><strong>{tournament.games_completed}<small> / {tournament.games_total}</small></strong></div>
      <div className="metric"><span>HANDS PER GAME</span><strong>{tournament.hands}</strong></div>
    </div>
    <section className="panel match-results tournament-standings-panel" aria-label="Tournament standings">
      <div className="section-heading">
        <div>
          <div className="eyebrow">STANDINGS</div>
          <h2>Who's leading</h2>
        </div>
        <span className="quiet">1 point per win or bye · {tournament.games_completed} of {tournament.games_total} games decided</span>
      </div>
      {tournament.standings.length ? <div className="tournament-standings">
        {tournament.standings.map((standing, index) => <div className="tournament-standing" data-player-id={standing.player_id} key={standing.player_id}>
          <span className="result-rank">{String(index + 1).padStart(2, "0")}</span>
          <BotAvatar playerId={standing.player_id} name={standing.name} size={34}/>
          <span className="result-player">
            <strong>{standing.name}</strong>
            <small>{standing.played} PLAYED · {standing.wins}W {standing.losses}L {standing.draws}D{standing.byes ? ` · ${standing.byes} BYE` : ""}</small>
          </span>
          <div className="tournament-standing-stats">
            <span><strong>{formatPoints(standing.points)}</strong><small>POINTS</small></span>
            <span><strong>{formatPoints(standing.buchholz)}</strong><small>BUCHHOLZ</small></span>
            <span><strong>{formatNetChips(standing.net_chips, tournament.big_blind)}</strong><small>NET CHIPS</small></span>
          </div>
        </div>)}
      </div> : <div className="empty compact"><h3>No standings yet</h3><p>Entrants will appear here once the tournament is created.</p></div>}
    </section>
    <section className="history-section">
      <div className="section-heading">
        <div>
          <div className="eyebrow">ROUND BY ROUND</div>
          <h2>Pairings</h2>
        </div>
        <span className="quiet">{tournament.completed_rounds} of {tournament.rounds} rounds complete · {tournament.games_completed} / {tournament.games_total} games complete</span>
      </div>
      {(tournament.status === "queued" || tournament.status === "running") && tournament.games_running > 0 && <div className="notice" role="status">Tournament in progress · {tournament.games_running} {tournament.games_running === 1 ? "game" : "games"} running now.</div>}
      {rounds.length ? rounds.map(([round, pairings]) => {
        const boards = pairings.filter(pairing => !pairing.bye);
        const completed = boards.filter(pairing => pairing.status === "completed" || pairing.status === "stopped").length;
        const byes = pairings.length - boards.length;
        return <div className="tournament-round" key={round}>
          <div className="tournament-round-head">
            <h3>Round {round}</h3>
            <span className="quiet">{completed} / {boards.length} {boards.length === 1 ? "board" : "boards"} settled{byes ? ` · ${byes} bye` : ""}</span>
          </div>
          <div className="tournament-pairing-list">
            {pairings.map(pairing => <div className="tournament-pairing" key={`${pairing.round}-${pairing.board}`}>
              <span className="tournament-board">{pairing.bye ? "BYE" : `BOARD ${pairing.board}`}</span>
              <span className="tournament-pairing-players">
                <span className="tournament-player"><BotAvatar playerId={pairing.player_a.player_id} name={pairing.player_a.name} size={24}/><strong>{pairing.player_a.name}</strong></span>
                {pairing.player_b ? <>
                  <span className="quiet">vs</span>
                  <span className="tournament-player"><BotAvatar playerId={pairing.player_b.player_id} name={pairing.player_b.name} size={24}/><strong>{pairing.player_b.name}</strong></span>
                </> : <span className="quiet">receives a bye</span>}
              </span>
              <span className="tournament-result">{pairing.result}</span>
              <Status value={pairing.status}/>
              {pairing.game_id ? <Link className="text-link" to={`/games/${pairing.game_id}`}>View game →</Link> : <span/>}
            </div>)}
          </div>
        </div>;
      }) : <div className="empty compact"><span className="empty-icon">♠</span><h3>Pairings not ready yet</h3><p>The first round will be paired as soon as the tournament starts.</p></div>}
    </section>
  </Shell>;
}
