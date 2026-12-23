import { useCallback, useRef, useState } from "react";
import type { Entry } from "./types";

export interface PaneState {
  path: string;
  entries: Entry[];
  loading: boolean;
  error: string | null;
  selection: Set<string>;
}

const EMPTY: PaneState = { path: "", entries: [], loading: false, error: null, selection: new Set() };

export function errorMessage(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** State for one file-listing pane: current directory, selection and loading status. */
export function usePane(loader: (path: string) => Promise<{ path: string; entries: Entry[] }>) {
  const [state, setState] = useState<PaneState>(EMPTY);
  // Last path that loaded successfully; `path` and `entries` must always describe the same directory.
  const loadedPath = useRef("");
  const requestSeq = useRef(0);
  const loaderRef = useRef(loader);
  loaderRef.current = loader;

  const load = useCallback(async (path: string) => {
    const mine = ++requestSeq.current;
    setState((s) => ({ ...s, path, loading: true, error: null, selection: new Set() }));
    try {
      const listing = await loaderRef.current(path);
      if (mine !== requestSeq.current) return;
      loadedPath.current = listing.path;
      setState((s) => ({ ...s, path: listing.path, entries: listing.entries, loading: false }));
    } catch (e) {
      if (mine !== requestSeq.current) return;
      setState((s) => ({ ...s, path: loadedPath.current, loading: false, error: errorMessage(e) }));
    }
  }, []);

  const reload = useCallback(() => {
    if (loadedPath.current) return load(loadedPath.current);
  }, [load]);

  const reset = useCallback(() => {
    requestSeq.current++;
    loadedPath.current = "";
    setState(EMPTY);
  }, []);

  const setSelection = useCallback(
    (update: (prev: Set<string>) => Set<string>) => setState((s) => ({ ...s, selection: update(s.selection) })),
    [],
  );

  const clearSelection = useCallback(() => setSelection(() => new Set()), [setSelection]);

  const dismissError = useCallback(() => setState((s) => ({ ...s, error: null })), []);

  return { state, load, reload, reset, setSelection, clearSelection, dismissError };
}

export type Pane = ReturnType<typeof usePane>;
