import { useEffect, useMemo, useState } from "react";
import type { FormEvent } from "react";
import { Link, useNavigate } from "react-router-dom";
import { type Bot, type PlayCreateResponse } from "../api";
import { BotPicker } from "../components/BotPicker";
import { BotAvatar } from "../components/BotAvatar";
import { ErrorBox, Shell } from "../components/Layout";
import { useAdminSocket } from "../hooks/useAdminSocket";
import { savePlayToken } from "./session";

export function PlaySetupPage() {
  const { socket } = useAdminSocket();
  const navigate = useNavigate();
  const [bots, setBots] = useState<Bot[]>([]);
  const [selected, setSelected] = useState<string[]>([]);
  const [hands, setHands] = useState("100");
  const [stack, setStack] = useState("100");
  const [loading, setLoading] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    if (!socket) return;
    let active = true;
    void socket.request<{ bots: Bot[] }>("bots.list")
      .then(body => { if (active) setBots(body.bots); })
      .catch(caught => { if (active) setError(caught instanceof Error ? caught.message : "Could not load registered bots"); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [socket]);

  const selectedSeats = useMemo(() => selected
    .map(id => bots.find(bot => bot.id === id))
    .filter((bot): bot is Bot => Boolean(bot)), [selected, bots]);

  const addBot = (group: Bot[]) => {
    const available = group.find(bot => !selected.includes(bot.id));
    if (available && selected.length < 5) setSelected(old => [...old, available.id]);
  };
  const removeBot = (group: Bot[]) => {
    const selectedId = [...group].reverse().find(bot => selected.includes(bot.id))?.id;
    if (selectedId) setSelected(old => old.filter(id => id !== selectedId));
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setError("");
    if (selected.length < 1) {
      setError("Choose at least one bot opponent.");
      return;
    }
    if (selected.length > 5) {
      setError("Choose at most five bot opponents.");
      return;
    }
    if (!/^[1-9]\d*$/.test(hands) || Number(hands) > 100000) {
      setError("Max hands must be a whole number from 1 to 100000.");
      return;
    }
    if (!/^[1-9]\d*$/.test(stack) || BigInt(stack) * 2n > 9223372036854775807n) {
      setError("Starting stack must be a positive whole number of big blinds that fits match storage.");
      return;
    }
    setSubmitting(true);
    try {
      const body = await socket!.request<PlayCreateResponse>("play.create", {
        bot_ids: selected,
        hands: Number(hands),
        initial_stack: (BigInt(stack) * 2n).toString(),
        small_blind: "1",
        big_blind: "2",
      });
      savePlayToken(body.game_id, body.token);
      navigate(`/play/${body.game_id}`);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : "Could not start play session");
    } finally {
      setSubmitting(false);
    }
  };

  return <Shell>
    <div className="eyebrow">PLAY / TABLE SETUP</div>
    <div className="form-heading">
      <div>
        <h1>Play with bots<span className="brand-dot">.</span></h1>
        <p>Take a seat against registered local bots.</p>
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
              <h2>Your seat</h2>
              <p>You always hold seat 01. Bots fill the remaining seats in the order you choose.</p>
            </div>
          </div>
          <div className="play-hero-seat">
            <BotAvatar playerId="human" name="You" size={44}/>
            <span className="participant-name"><strong>You</strong><small>SEAT 01 · HUMAN</small></span>
            <span className="play-seat-badge">HERO</span>
          </div>
        </section>
        <section className="panel">
          <div className="panel-title">
            <span className="step">02</span>
            <div>
              <h2>Choose opponents</h2>
              <p>Add one to five registered bot seats. The same bot type can fill multiple seats when available.</p>
            </div>
            <span className="selected-count">{selected.length} SELECTED</span>
          </div>
          {loading ? <div className="loading"><span className="spinner"/>Loading registered bots…</div> : bots.length ? (
            <BotPicker bots={bots} selected={selected} onAdd={addBot} onRemove={removeBot} maxSelected={5}/>
          ) : (
            <div className="empty compact"><h3>No bots registered</h3><p>Configure ADMIN_BOT_REGISTRY in the Admin BFF.</p></div>
          )}
          {selectedSeats.length > 0 && (
            <div className="play-seat-summary" aria-label="Selected seats">
              <span className="id-label">TABLE LINEUP</span>
              <div className="play-seat-list">
                <span className="play-seat-chip"><BotAvatar playerId="human" name="You" size={22}/><span>You</span><small>SEAT 01</small></span>
                {selectedSeats.map((bot, index) => (
                  <span className="play-seat-chip" key={bot.id}>
                    <BotAvatar bot={bot} size={22}/>
                    <span>{bot.name}</span>
                    <small>SEAT {String(index + 2).padStart(2, "0")}</small>
                  </span>
                ))}
              </div>
            </div>
          )}
        </section>
        <section className="panel">
          <div className="panel-title">
            <span className="step">03</span>
            <div>
              <h2>Session settings</h2>
              <p>Set the session length and starting stack. Blinds stay at 1 / 2 for this flow.</p>
            </div>
          </div>
          <div className="settings-grid">
            <label>Starting stack (big blinds)<input type="number" min="1" value={stack} onChange={event => setStack(event.target.value)}/><small>100 BB = 200 chips at 1 / 2 blinds</small></label>
            <label>Max hands<input type="number" min="1" max="100000" value={hands} onChange={event => setHands(event.target.value)}/><small>The session ends after 1–100,000 hands or when one player remains</small></label>
          </div>
        </section>
      </div>
      <aside className="review-card">
        <div className="eyebrow">TABLE PREVIEW</div>
        <h2>Ready to take a seat?</h2>
        <p>Review your table before the first hand is dealt.</p>
        <div className="review-line"><span>Players</span><strong>{selectedSeats.length + 1}</strong></div>
        <div className="review-line"><span>Opponents</span><strong>{selectedSeats.length || "—"}</strong></div>
        <div className="review-line"><span>Max hands</span><strong>{hands || "—"}</strong></div>
        <div className="review-line"><span>Starting stack</span><strong>{stack ? `${stack} BB` : "—"}</strong></div>
        <div className="review-line"><span>Blinds</span><strong>1 / 2</strong></div>
        <button className="button primary full" disabled={submitting || loading || selected.length < 1} type="submit">
          {submitting ? <><span className="spinner dark"/>Taking your seat…</> : "Take a seat →"}
        </button>
        <small className="safe-note">Play stays local through your Admin BFF.</small>
      </aside>
    </form>
  </Shell>;
}
