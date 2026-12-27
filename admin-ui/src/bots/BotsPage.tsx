import { useEffect, useRef, useState } from "react";
import { Link } from "react-router-dom";
import { type AdminSocket, type Bot, type BotDetail } from "../api";
import { BotAvatar } from "../components/BotAvatar";
import { ErrorBox, Shell, Status, time } from "../components/Layout";
import { useAdminSocket } from "../hooks/useAdminSocket";

function descriptionFor(bot: Bot) {
  const description = bot.description?.trim();
  return description || "No description provided for this bot.";
}

export function BotsPage() {
  const { socket } = useAdminSocket();
  const [bots, setBots] = useState<Bot[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [activeBot, setActiveBot] = useState<Bot | null>(null);

  useEffect(() => {
    if (!socket) return;
    let active = true;
    void socket.request<{ bots: Bot[] }>("bots.list")
      .then(body => { if (active) setBots(body.bots); })
      .catch(caught => { if (active) setError(caught instanceof Error ? caught.message : "Unable to load registered bots"); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [socket]);

  return <Shell>
    <section className="page-heading">
      <div>
        <div className="eyebrow">CONTROL ROOM / BOT DIRECTORY</div>
        <h1>Bots <span className="heading-count">{bots.length.toString().padStart(2, "0")}</span></h1>
        <p>Meet the players registered with your Admin BFF.</p>
      </div>
      <div className="page-heading-actions">
        <Link className="button secondary" to="/matches">Browse matches</Link>
        <Link className="button primary" to="/games/new">＋ Start a match</Link>
      </div>
    </section>
    <ErrorBox message={error}/>
    {loading ? <div className="loading"><span className="spinner"/>Loading registered bots…</div> : bots.length ? (
      <div className="bot-directory-grid">
        {bots.map(bot => <button
          className="bot-profile-card"
          type="button"
          key={bot.id}
          onClick={() => setActiveBot(bot)}
          aria-label={`View ${bot.name} details`}
        >
          <span className="bot-profile-head">
            <BotAvatar bot={bot} size={56}/>
            <span className="bot-profile-title">
              <span className="eyebrow">REGISTERED BOT</span>
              <strong>{bot.name}</strong>
              <small>PLAYER {bot.player_id}</small>
            </span>
          </span>
          <span className="bot-profile-description">{descriptionFor(bot)}</span>
          <span className="bot-profile-more">View profile <span aria-hidden="true">→</span></span>
        </button>)}
      </div>
    ) : error ? null : (
      <div className="empty compact">
        <span className="empty-icon">♠</span>
        <h3>No bots registered</h3>
        <p>Configure ADMIN_BOT_REGISTRY in the Admin BFF.</p>
      </div>
    )}
    {activeBot && <BotProfileModal key={activeBot.id} socket={socket} bot={activeBot} onClose={() => setActiveBot(null)}/>}
  </Shell>;
}

function BotProfileModal({ socket, bot, onClose }: { socket: AdminSocket | undefined; bot: Bot; onClose: () => void }) {
  const [detail, setDetail] = useState<BotDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [retryToken, setRetryToken] = useState(0);
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => { if (event.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  useEffect(() => { closeRef.current?.focus(); }, []);

  useEffect(() => {
    if (!socket) return;
    let active = true;
    setLoading(true);
    setError("");
    void socket.request<BotDetail>("bots.get", { bot_id: bot.id })
      .then(body => { if (active) setDetail(body); })
      .catch(caught => { if (active) setError(caught instanceof Error ? caught.message : "Unable to load bot details"); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [socket, bot.id, retryToken]);

  return <div className="modal-backdrop" onMouseDown={event => { if (event.target === event.currentTarget) onClose(); }}>
    <div className="bot-modal" role="dialog" aria-modal="true" aria-labelledby="bot-modal-title">
      <header className="bot-modal-header">
        <div className="bot-modal-identity">
          <BotAvatar bot={bot} size={64}/>
          <div>
            <div className="eyebrow">BOT PROFILE</div>
            <h2 id="bot-modal-title">{bot.name}</h2>
            <p className="quiet">PLAYER {bot.player_id}</p>
          </div>
        </div>
        <button className="bot-modal-close" type="button" ref={closeRef} onClick={onClose} aria-label="Close bot details">×</button>
      </header>
      {loading ? <div className="loading"><span className="spinner"/>Loading bot profile…</div> : error ? (
        <div className="bot-modal-error">
          <ErrorBox message={error}/>
          <button className="button secondary" type="button" onClick={() => setRetryToken(value => value + 1)}>Try again</button>
        </div>
      ) : detail ? <>
        <section className="bot-modal-section">
          <h3>Description</h3>
          <p>{descriptionFor(detail.bot)}</p>
        </section>
        <section className="bot-modal-stats" aria-label="Bot record">
          <div className="bot-stat"><span>GAMES PLAYED</span><strong>{detail.stats.games}</strong></div>
          <div className="bot-stat"><span>WINS</span><strong>{detail.stats.wins}</strong></div>
        </section>
        <section className="bot-modal-section">
          <div className="bot-modal-section-heading">
            <h3>Recent matches</h3>
            <span className="quiet">Last {detail.recent_matches.length} {detail.recent_matches.length === 1 ? "match" : "matches"}</span>
          </div>
          {detail.recent_matches.length ? <div className="bot-recent-list">
            {detail.recent_matches.map(match => <Link
              className="bot-recent-row"
              to={`/matches/${match.match_id}`}
              key={match.match_id}
              onClick={onClose}
            >
              <span className="bot-recent-id"><span className="id-label">MATCH</span><strong>#{match.match_id}</strong></span>
              <span className="bot-recent-meta"><Status value={match.status}/><small>{time(match.created_at)}</small></span>
              <span className="bot-recent-record"><strong>{match.wins} {match.wins === 1 ? "WIN" : "WINS"}</strong><small>{match.games} {match.games === 1 ? "GAME" : "GAMES"}</small></span>
              <span className="row-arrow" aria-hidden="true">↗</span>
            </Link>)}
          </div> : <p className="bot-recent-empty quiet">No matches recorded for this bot yet.</p>}
        </section>
      </> : null}
    </div>
  </div>;
}
