import { listen, type EventCallback } from "@tauri-apps/api/event";
import { useEffect, useEffectEvent } from "react";

export function messageFor(error: unknown) {
  return typeof error === "string" ? error : error instanceof Error ? error.message : "Terjadi kesalahan. Coba lagi.";
}

export function useNativeEvent<T>(name: string, handler: EventCallback<T>) {
  const onEvent = useEffectEvent(handler);
  useEffect(() => {
    const subscription = listen<T>(name, (event) => onEvent(event));
    subscription.catch(console.error);
    return () => { void subscription.then((unlisten) => unlisten()).catch(() => {}); };
  }, [name]);
}

export function percent(number: number | null) {
  return number === null ? "—" : `${Math.round(number)}%`;
}
