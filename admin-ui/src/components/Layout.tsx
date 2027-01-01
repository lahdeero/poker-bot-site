import React from "react";
import { Link } from "react-router-dom";

export function time(value: number | null) { return value ? new Date(value * 1000).toLocaleString() : "—"; }
export function statusLabel(status: string) { return status.replaceAll("_", " "); }
export function Status({ value }: { value: string }) { return <span className={`status status-${value}`}>{statusLabel(value)}</span>; }
export function ErrorBox({ message }: { message: string }) { return message ? <div className="error" role="alert">{message}</div> : null; }
export function Header() { return <header className="topbar"><Link className="brand" to="/matches"><span className="brand-mark">♠</span><span>PokerBotSite<span className="brand-dot">.</span><small>Poker for bots</small></span></Link><nav><Link to="/matches">Matches</Link><Link to="/bots">Bots</Link><Link className="tournaments-link" to="/tournaments">Tournaments</Link><Link className="play-link" to="/play">Play</Link><Link className="new-link" to="/games/new">+ New match</Link></nav></header>; }
export function Shell({ children }: { children: React.ReactNode }) { return <><Header/><main>{children}</main><footer><span>PokerBotSite / LOCAL MATCH CONTROL</span><span>Admin BFF · WebSocket v1</span></footer></>; }
