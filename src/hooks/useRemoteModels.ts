import { useCallback, useEffect, useRef, useState } from "react";
import { commands, type ModelInfo } from "@/bindings";

/**
 * Fetches and manages the models on a remote Handy server (the selected backend
 * in Remote mode). Polls for download progress and exposes select/download.
 */
export function useRemoteModels(address: string) {
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [current, setCurrent] = useState<string>("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  // True while a select is in flight. The server takes seconds to load+warm a
  // model, during which /health still reports the *previous* model — so the
  // background poll must not overwrite the optimistically-selected current.
  const selectingRef = useRef(false);

  const refresh = useCallback(async () => {
    if (!address) return;
    try {
      const list = await commands.listRemoteModels(address);
      if (list.status === "ok") {
        setModels(list.data);
        setError(null);
      } else {
        setError(list.error);
      }
      if (!selectingRef.current) {
        const cur = await commands.getRemoteCurrentModel(address);
        if (cur.status === "ok" && !selectingRef.current) setCurrent(cur.data);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, [address]);

  useEffect(() => {
    setLoading(true);
    refresh();
    const id = setInterval(refresh, 2500);
    return () => clearInterval(id);
  }, [refresh]);

  const selectModel = useCallback(
    async (id: string) => {
      selectingRef.current = true;
      setBusyId(id);
      setCurrent(id); // optimistic — reflect the click immediately
      try {
        const res = await commands.selectRemoteModel(address, id);
        if (res.status !== "ok") setError(res.error);
      } finally {
        setBusyId(null);
        selectingRef.current = false;
        await refresh();
      }
    },
    [address, refresh],
  );

  const downloadModel = useCallback(
    async (id: string) => {
      const res = await commands.downloadRemoteModel(address, id);
      if (res.status === "error") setError(res.error);
      await refresh();
    },
    [address, refresh],
  );

  const deleteModel = useCallback(
    async (id: string) => {
      const res = await commands.deleteRemoteModel(address, id);
      if (res.status === "error") setError(res.error);
      await refresh();
    },
    [address, refresh],
  );

  return {
    models,
    current,
    loading,
    error,
    busyId,
    selectModel,
    downloadModel,
    deleteModel,
    refresh,
  };
}
