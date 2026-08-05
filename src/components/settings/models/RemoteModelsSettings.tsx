import { type FC } from "react";
import { useTranslation } from "react-i18next";
import { ask } from "@tauri-apps/plugin-dialog";
import { ModelCard, type ModelCardStatus } from "@/components/onboarding";
import type { ModelInfo } from "@/bindings";
import { useRemoteModels } from "@/hooks/useRemoteModels";

const isLegacy = (m: ModelInfo): boolean =>
  typeof m.source === "object" && "Url" in m.source;

/**
 * Models tab content when a remote server is the active backend: lists the
 * server's models and drives select/download over HTTP.
 */
export const RemoteModelsSettings: FC<{ address: string }> = ({ address }) => {
  const { t } = useTranslation();
  const {
    models,
    current,
    loading,
    error,
    busyId,
    selectModel,
    downloadModel,
    deleteModel,
  } = useRemoteModels(address);

  const handleDelete = async (id: string) => {
    const model = models.find((m) => m.id === id);
    const confirmed = await ask(
      t("settings.models.remote.deleteConfirm", { model: model?.name ?? id }),
      { title: t("settings.models.deleteTitle"), kind: "warning" },
    );
    if (confirmed) await deleteModel(id);
  };

  const statusOf = (m: ModelInfo): ModelCardStatus => {
    if (m.is_downloading) return "downloading";
    if (busyId === m.id) return "switching";
    if (m.id === current) return "active";
    if (m.is_downloaded) return "available";
    return "downloadable";
  };

  const progressOf = (m: ModelInfo): number | undefined =>
    m.is_downloading && m.size_mb > 0
      ? Math.min(100, (m.partial_size / (m.size_mb * 1024 * 1024)) * 100)
      : undefined;

  const visible = models.filter((m) => !(isLegacy(m) && !m.is_downloaded));

  const noop = () => {};

  if (loading && models.length === 0) {
    return (
      <div className="flex items-center justify-center py-8">
        <div className="w-6 h-6 border-2 border-logo-primary border-t-transparent rounded-full animate-spin" />
      </div>
    );
  }

  return (
    <div className="space-y-4">
      <p className="text-sm text-text/60">
        {t("settings.models.remote.heading", { address })}
      </p>
      {error && (
        <div className="text-sm text-red-500">
          {t("settings.models.remote.error", { error })}
        </div>
      )}

      {/* One list in the server's fixed rank order. Deliberately NOT split into
          downloaded/available: a model changing download state must not jump
          position (that reflow made clicks land on the wrong row). Its badge
          changes in place instead. */}
      <div className="space-y-3">
        {visible.map((m) => (
          <ModelCard
            key={m.id}
            model={m}
            status={statusOf(m)}
            onSelect={selectModel}
            onDownload={downloadModel}
            onDelete={handleDelete}
            onCancel={noop}
            downloadProgress={progressOf(m)}
            showRecommended={!m.is_downloaded}
          />
        ))}
      </div>
    </div>
  );
};
