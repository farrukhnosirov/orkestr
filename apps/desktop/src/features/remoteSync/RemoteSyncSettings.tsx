/** Settings → "Remote & Sync": remote access (devices) + encrypted project sync. */
import { moduleOfFeature } from "../../modules/catalog";
import { useModuleEnabled } from "../../modules/store";
import type { SettingsSectionProps } from "../settings/sections";
import { RemotePanel } from "./RemotePanel";
import { SyncPanel } from "./SyncPanel";
import "./remoteSync.css";

export function RemoteSyncSettings({ projectId }: SettingsSectionProps) {
  // Two modules share the section: each part shows only while its module is enabled.
  const syncOn = useModuleEnabled(moduleOfFeature("sync"));
  const remoteOn = useModuleEnabled(moduleOfFeature("remote"));
  return (
    <div className="rs-settings">
      {syncOn && <SyncPanel projectId={projectId} />}
      {remoteOn && <RemotePanel />}
    </div>
  );
}
