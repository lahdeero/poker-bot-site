import { useEffect, useRef, useState } from "react";
import { AdminSocket } from "../api";

export function useAdminSocket(onReconnect?: () => void) {
  const [socket, setSocket] = useState<AdminSocket>();
  const [connectionLost, setConnectionLost] = useState(false);
  const reconnectRef = useRef(onReconnect);
  reconnectRef.current = onReconnect;

  useEffect(() => {
    const client = new AdminSocket();
    const off = client.onEvent(event => {
      if (event.type === "connection.lost") setConnectionLost(true);
      else if (event.type === "connection.reconnected") {
        setConnectionLost(false);
        reconnectRef.current?.();
      }
    });
    setSocket(client);
    return () => {
      off();
      client.close();
    };
  }, []);

  return { socket, connectionLost };
}
