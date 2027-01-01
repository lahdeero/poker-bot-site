import { useEffect, useMemo, useState } from "react";
import type { FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";
import { type Bot, type TournamentSummary } from "../api";
import { BotAvatar } from "../components/BotAvatar";
import { BotPicker } from "../components/BotPicker";
import { ErrorBox, Shell, Status, time } from "../components/Layout";
import { formatBigBlinds } from "../hand/timeline";
import { useAdminSocket } from "../hooks/useAdminSocket";

const DEFAULT_ROUNDS = "3";
const SMALL_BLIND = "1";
const BIG_BLIND = "2";
const HANDS_PER_GAME = 20;
const BLINDS_LABEL = `${formatBigBlinds(SMALL_BLIND, BIG_BLIND)} / ${formatBigBlinds(BIG_BLIND, BIG_BLIND)}`;

function formatTournamentType(value: string) {
  return value === "swiss" ? "Swiss" : value;
}

export function TournamentsPage() {
  const { socket } = useAdminSocket();
  const navigate = useNavigate();
  const [bots, setBots] = useState<Bot[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [format, setFormat] = useState("swiss");
  const [rounds, setRounds] = useState(DEFAULT_ROUNDS);
  const [tournaments, setTournaments] = useState<TournamentSummary[]>([]);
  const [loadingBots, setLoadingBots] = useState(true);
  const [loadingList, setLoadingList] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");
  const [listError, setListError] = useState("");

  useEffect(() => {
    if (!socket) return;
    let active = true;
    void socket.request<{ bots: Bot[] }>("bots.list")
      .then(body => {
        if (!active) return;
        setBots(body.bots);
        setSelected(body.bots.map(bot => bot.id));
      })
      .catch(caught => { if (active) setError(caught instanceof Error ? caught.message : "Could not load registered bots"); })
      .finally(() => { if (active) setLoadingBots(false); });
    return () => { active = false; };
  }, [socket]);

  const refreshTournaments = async () => {
    if (!socket) return;
    try {
      const body = await socket.request<{ tournaments: TournamentSummary[] }>("tournaments.list", { limit: 10, offset: 0 });
      setTournaments(body.tournaments);
      setListError("");
    } catch (caught) {
      setListError(caught instanceof Error ? caught.message : "Could not load tournaments");
    } finally {
      setLoadingList(false);
    }
  };

  useEffect(() => {
    if (!socket) return;
    void refreshTournaments();
    const off = socket.onEvent(message => {
      if (message.type === "tournaments.changed" || message.type === "games.changed" || message.type === "connection.reconnected") void refreshTournaments();
    });
    const timer = window.setInterval(() => { if (document.visibilityState === "visible") void refreshTournaments(); }, 15_000);
    return () => { off(); window.clearInterval(timer); };
  }, [socket]);

  const selectedSeats = useMemo(() => selected
    .map(id => bots.find(bot => bot.id === id))
    .filter((bot): bot is Bot => Boolean(bot)), [selected, bots]);
  const gamesPerRound = Math.floor(selected.length / 2);

  const addBot = (group: Bot[]) => {
    const available = group.find(bot => !selected.includes(bot.id));
    if (available) setSelected(old => [...old, available.id]);
  };
  const removeBot = (group: Bot[]) => {
    const selectedId = [...group].reverse().find(bot => selected.includes(bot.id))?.id;
    if (selectedId) setSelected(old => old.filter(id => id !== selectedId));
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setError("");
    if (selected.length < 2) {
      setError("Choose at least two bots to start a tournament.");
      return;
    }
    if (format !== "swiss") {
      setError("Only Swiss tournaments are supported right now.");
      return;
    }
    if (!/^[1-9]\d*$/.test(rounds) || Number(rounds) > 100) {
      setError("Number of rounds must be a whole number from 1 to 100.");
      return;
    }
    setSubmitting(true);
    try {
      const body = await socket!.request<{ tournament_id: string }>("tournaments.create", {
        bot_ids: selected,
        format,
        rounds: Number(rounds),
      });
      navigate(`/tournaments/${body.tournament_id}`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : "Could not start tournament");
    } finally {
      setSubmitting(false);
    }
  };

  return <Shell>
    <div className="eyebrow">CONTROL ROOM / TOURNAMENTS</div>
    <div className="form-heading">
      <div>
        <h1>Tournaments<span className="brand-dot">.</span></h1>
        <p>Run heads-up Swiss tournaments across your registered bots.</p>
      </div>
      <Link className="text-link" to="/matches">← Back to matches</Link>
    </div>
    <ErrorBox message={error}/>
    <form className="setup-layout" onSubmit={submit}>
      <div className="setup-main">
        <section className="panel">
          <div className="panel-title">
            <span className="step">01</span>
            <div>
              <h2>Choose participants</h2>
              <p>Every registered bot attends by default. Remove or add seats to set the field.</p>
            </div>
            <span className="selected-count">{selected.length} SELECTED</span>
          </div>
          {loadingBots ? <div className="loading"><span className="spinner"/>Loading registered bots…</div> : bots.length ? (
            <BotPicker bots={bots} selected={selected} onAdd={addBot} onRemove={removeBot}/>
          ) : (
            <div className="empty compact"><h3>No bots registered</h3><p>Configure ADMIN_BOT_REGISTRY in the Admin BFF.</p></div>
          )}
        </section>
        <section className="panel">
          <div className="panel-title">
            <span className="step">02</span>
            <div>
              <h2>Tournament format</h2>
              <p>Pair bots heads-up for the requested number of Swiss rounds.</p>
            </div>
          </div>
          <div className="settings-grid">
            <label>Tournament type
              <select value={format} onChange={event => setFormat(event.target.value)}>
                <option value="swiss">Swiss</option>
              </select>
              <small>Swiss pairing gives each bot one opponent per round, with a bye for an odd field.</small>
            </label>
            <label>Number of rounds
              <input type="number" min="1" max="100" value={rounds} onChange={event => setRounds(event.target.value)}/>
              <small>Whole number from 1 to 100</small>
            </label>
          </div>
          <p className="tournament-format-note">Heads-up only for now: every game seats one bot against one bot. Each game is capped at {HANDS_PER_GAME} hands with a 100 BB stack.</p>
        </section>
      </div>
      <aside className="review-card">
        <div className="eyebrow">TOURNAMENT PREVIEW</div>
        <h2>Ready to pair them up?</h2>
        <p>Review your field and format before round one begins.</p>
        <div className="review-line"><span>Players</span><strong>{selectedSeats.length || "—"}</strong></div>
        <div className="review-line"><span>Format</span><strong>Heads-up</strong></div>
        <div className="review-line"><span>Type</span><strong>{formatTournamentType(format)}</strong></div>
        <div className="review-line"><span>Rounds</span><strong>{rounds || "—"}</strong></div>
        <div className="review-line"><span>Games per round</span><strong>{selectedSeats.length >= 2 ? gamesPerRound || 1 : "—"}</strong></div>
        <div className="review-line"><span>Hands per game</span><strong>{HANDS_PER_GAME}</strong></div>
        <div className="review-line"><span>Starting stack</span><strong>100 BB</strong></div>
        <div className="review-line"><span>Blinds</span><strong>{BLINDS_LABEL}</strong></div>
        <button className="button primary full" disabled={submitting || loadingBots || selected.length < 2} type="submit">
          {submitting ? <><span className="spinner dark"/>Starting tournament…</> : "Start tournament →"}
        </button>
        <small className="safe-note">The tournament runs locally through your Admin BFF.</small>
      </aside>
    </form>
    <section className="history-section tournament-archive" aria-label="Recent tournaments">
      <div className="section-heading">
        <div>
          <div className="eyebrow">TOURNAMENT ARCHIVE</div>
          <h2>Recent tournaments</h2>
        </div>
        <span className="quiet">{tournaments.length ? `${tournaments.length} shown` : "No tournaments yet"}</span>
      </div>
      <ErrorBox message={listError}/>
      {loadingList ? <div className="loading"><span className="spinner"/>Loading tournaments…</div> : tournaments.length ? (
        <div className="game-list">
          {tournaments.map(tournament => {
            const percent = tournament.rounds ? Math.min(100, tournament.completed_rounds / tournament.rounds * 100) : 0;
            return <Link className="tournament-row" to={`/tournaments/${tournament.tournament_id}`} key={tournament.tournament_id}>
              <div className="game-id"><span className="id-label">TOURNAMENT</span><strong>#{tournament.tournament_id}</strong><small>{time(tournament.created_at)}</small></div>
              <div className="game-progress">
                <div className="progress-label"><span>ROUNDS COMPLETE</span><span>{tournament.completed_rounds} / {tournament.rounds}</span></div>
                <div className="progress-track"><span style={{ width: `${percent}%` }}/></div>
              </div>
              <div className="match-players-cell">
                <span className="id-label">PLAYERS</span>
                <div className="match-players">{tournament.entrants.map(entrant => <span className="match-player" key={entrant.player_id}><BotAvatar playerId={entrant.player_id} name={entrant.name} size={24}/><span className="match-player-name"><strong>{entrant.name}</strong></span></span>)}</div>
              </div>
              <div className="game-finished"><span className="id-label">FORMAT</span><small>{formatTournamentType(tournament.format)} · Heads-up</small></div>
              <Status value={tournament.status}/>
              <span className="row-arrow">↗</span>
            </Link>;
          })}
        </div>
      ) : <div className="empty compact"><h3>No tournaments yet</h3><p>Start a tournament above to see standings and pairings here.</p></div>}
    </section>
  </Shell>;
}
