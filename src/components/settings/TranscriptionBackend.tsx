import { type FC, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingContainer } from "../ui/SettingContainer";
import { Dropdown, type DropdownOption } from "../ui/Dropdown";
import { useSettings } from "../../hooks/useSettings";
import { commands, type RemoteServer } from "@/bindings";

type Mode = "local" | "remote" | "server";

interface TranscriptionBackendProps {
  descriptionMode?: "tooltip" | "inline";
  grouped?: boolean;
}

/**
 * Single control for where transcription runs:
 *  - local:  on this device
 *  - remote: offloaded to a Handy server at a typed host:port
 *  - server: this device serves transcription to other Handy clients
 *
 * Server and client roles are mutually exclusive in the UI, so the dropdown
 * derives its value from `stt_server_enabled` / `stt_remote_server` and the
 * relevant field (address or port) appears in the same slot below it.
 */
export const TranscriptionBackend: FC<TranscriptionBackendProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();

  const serverEnabled = (getSetting("stt_server_enabled") as boolean) || false;
  const remoteAddress = (getSetting("stt_remote_server") as string) ?? "";
  const port = (getSetting("stt_server_port") as number) ?? 51888;

  const derivedMode: Mode = serverEnabled
    ? "server"
    : remoteAddress
      ? "remote"
      : "local";

  const remotePassword = (getSetting("stt_remote_password") as string) ?? "";
  const serverPassword = (getSetting("stt_server_password") as string) ?? "";

  const [mode, setMode] = useState<Mode>(derivedMode);
  const [draft, setDraft] = useState(remoteAddress);
  const [pwDraft, setPwDraft] = useState(remotePassword);
  const [serverPwDraft, setServerPwDraft] = useState(serverPassword);
  const [servers, setServers] = useState<RemoteServer[]>([]);

  useEffect(() => {
    setDraft(remoteAddress);
  }, [remoteAddress]);
  useEffect(() => {
    setPwDraft(remotePassword);
  }, [remotePassword]);
  useEffect(() => {
    setServerPwDraft(serverPassword);
  }, [serverPassword]);

  useEffect(() => {
    if (mode !== "remote") return;
    let active = true;
    const refresh = () => {
      commands
        .listRemoteServers()
        .then((list) => {
          if (active) setServers(list);
        })
        .catch(() => {});
    };
    refresh();
    const id = setInterval(refresh, 3000);
    return () => {
      active = false;
      clearInterval(id);
    };
  }, [mode]);

  const applyMode = async (next: Mode) => {
    setMode(next);
    if (next === "local") {
      await updateSetting("stt_server_enabled", false);
      await updateSetting("stt_remote_server", "");
    } else if (next === "remote") {
      await updateSetting("stt_server_enabled", false);
    } else {
      await updateSetting("stt_remote_server", "");
      await updateSetting("stt_server_enabled", true);
    }
  };

  const options: DropdownOption[] = [
    { value: "local", label: t("settings.models.backend.mode.local") },
    { value: "remote", label: t("settings.models.backend.mode.remote") },
    { value: "server", label: t("settings.models.backend.mode.server") },
  ];

  const inputClass =
    "w-full px-3 py-2 text-sm bg-mid-gray/10 border border-mid-gray/40 rounded-lg focus:outline-none focus:ring-1 focus:ring-logo-primary placeholder:text-text/40";

  return (
    <>
      <SettingContainer
        title={t("settings.models.backend.title")}
        description={t("settings.models.backend.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
        layout="horizontal"
      >
        <Dropdown
          options={options}
          selectedValue={mode}
          onSelect={(value) => applyMode(value as Mode)}
        />
      </SettingContainer>

      {mode === "remote" && (
        <div className="px-1 pb-2 space-y-2">
          <input
            type="text"
            value={draft}
            placeholder="192.168.1.20:51888"
            onChange={(e) => setDraft(e.target.value)}
            onBlur={() => updateSetting("stt_remote_server", draft.trim())}
            onKeyDown={(e) => {
              if (e.key === "Enter") updateSetting("stt_remote_server", draft.trim());
            }}
            className={inputClass}
          />
          <p className="text-xs text-text/50">
            {t("settings.models.backend.remote.hint")}
          </p>
          <input
            type="password"
            value={pwDraft}
            placeholder={t("settings.models.backend.remote.password")}
            onChange={(e) => setPwDraft(e.target.value)}
            onBlur={() => updateSetting("stt_remote_password", pwDraft)}
            className={inputClass}
          />
          {servers.length > 0 && (
            <div className="flex flex-wrap gap-2">
              {servers.map((server) => {
                const addr = `${server.addr}:${server.port}`;
                return (
                  <button
                    key={server.name}
                    type="button"
                    onClick={() => {
                      setDraft(addr);
                      updateSetting("stt_remote_server", addr);
                    }}
                    className="px-2 py-1 text-xs rounded-md bg-mid-gray/10 text-text/70 hover:bg-mid-gray/20 transition-colors"
                  >
                    {server.name} · {addr}
                    {server.model ? ` · ${server.model}` : ""}
                  </button>
                );
              })}
            </div>
          )}
        </div>
      )}

      {mode === "server" && (
        <div className="px-1 pb-2 space-y-2">
          <div className="flex items-center gap-2">
            <span className="text-sm text-text/70">
              {t("settings.models.backend.server.port")}
            </span>
            <input
              type="number"
              value={port}
              min={1024}
              max={65535}
              onChange={(e) =>
                updateSetting(
                  "stt_server_port",
                  parseInt(e.target.value, 10) || 51888,
                )
              }
              className="w-24 px-2 py-1 text-sm bg-mid-gray/10 border border-mid-gray/40 rounded-md focus:outline-none focus:ring-1 focus:ring-logo-primary"
            />
          </div>
          <input
            type="password"
            value={serverPwDraft}
            placeholder={t("settings.models.backend.server.password")}
            onChange={(e) => setServerPwDraft(e.target.value)}
            onBlur={() => updateSetting("stt_server_password", serverPwDraft)}
            className={inputClass}
          />
          <p className="text-xs text-text/50">
            {t("settings.models.backend.server.note")}
          </p>
        </div>
      )}
    </>
  );
};
