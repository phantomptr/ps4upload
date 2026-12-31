import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Navigate, useLocation, useSearchParams } from "react-router";
import { AppWindow, Gamepad2, Search, TriangleAlert } from "lucide-react";
import { EmptyState, Input, PageHeader, Tabs, tabId } from "../../components";
import { Automations } from "../../components/Automations";
import { SpeedLimit } from "../../components/SpeedLimitCard";
import { AccessibilitySettings } from "../../components/settings/AccessibilitySettings";
import { AlertsSettings } from "../../components/settings/AlertsSettings";
import { AppUpdates } from "../../components/settings/AppUpdatesCard";
import { BackupSettings } from "../../components/settings/BackupSettings";
import { ExperimentalSettings } from "../../components/settings/ExperimentalSettings";
import { HomeAssistantSettings } from "../../components/settings/HomeAssistantSettings";
import { KeepAwakeSettings, keepsScreenOnly } from "../../components/settings/KeepAwakeSettings";
import { LinuxGraphicsSettings } from "../../components/settings/LinuxGraphicsSettings";
import { EngineSettings } from "../../components/settings/EngineSettings";
import { MinionDefaults, MinionSettings } from "../../components/settings/MinionSettings";
import { NotificationSettings } from "../../components/settings/NotificationSettings";
import { PlayTogetherSettings } from "../../components/settings/PlayTogetherSettings";
import { ResetSettings } from "../../components/settings/ResetSettings";
import { SettingsFile } from "../../components/settings/SettingsFile";
import { SidebarSettings } from "../../components/settings/SidebarSettings";
import { TraySettings } from "../../components/settings/TraySettings";
import { TvModeSettings } from "../../components/settings/TvModeSettings";
import { TailscaleSettings } from "../../components/tailscale/TailscaleSettings";
import { t } from "../../i18n";
import { UpdateRow } from "../../layout/UpdateToast";
import { linuxGraphicsPossible } from "../../lib/linuxGraphics";
import { engineUrlSettable } from "../../lib/engineUrl";
import { isIOS, isMobile } from "../../lib/platform";
import { UPDATE_FROM_WORDS } from "../../lib/updateSource";
import { settingsMatches } from "../../lib/settingsSearch";
import { isTauriEnv } from "../../lib/tauriEnv";
import { useConsolesStore, type SavedConsole } from "../../state/consoles";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";
import { useSelectedAddr } from "../../state/selectedConsole";
import { trayPossible } from "../../state/tray";
import { PlayAppInstall } from "../Play/PlayAppInstall";
import { ConsoleSwitchSetting, LanguagePicker, StartFolder, TextSizePicker, ThemePicker, WakeToggle } from "./AppSections";
import { Connecting, NoPs4, OnOtherScreens, OwnPs4, Ps4Name, Ps4TailscaleSection, RemovePs4Upload, RestMode } from "./Ps4Sections";
import { SecureConnection } from "./SecureConnection";
import { isPhoneApp } from "../../lib/pickedFiles";
import { ArchivePasswords } from "../../components/ArchivePasswords";
import { ArtworkCache, FolderSizesSetting, SystemFiles, UploadBehavior } from "./UploadSections";
import { GroupHeading, Section } from "./SettingsLayout";
import { settingsConsole, settingsPlace, type SettingsTab } from "./settingsTabs";
import { useScrollToSection } from "./useScrollToSection";

// The Notifications screen's Settings tab.
export { NotificationsCard } from "../../components/settings/NotificationSettings";

/** One section, found in the search by its title (in this language or English) and a few words. */
interface Entry {
  id: string;
  titleKey: string;
  words?: string[];
  /** Titles of settings inside it, by key. */
  alsoKeys?: string[];
  /** The whole width. */
  full?: boolean;
  badge?: ReactNode;
  /** The body is a panel with its own title. */
  bare?: boolean;
  node: ReactNode;
}

interface Group {
  id: string;
  tab: SettingsTab;
  titleKey: string;
  entries: Entry[];
}

/**
 * Settings, in two tabs: App (this device, and choices that are the same for every console) and
 * This PS4 (the settings of the console picked at the top), each a page of groups. A link for
 * another console (`?console=`) picks it first. Addresses: settingsTabs.ts. The search shows the sections it finds in both tabs.
 */
export default function Settings() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const location = useLocation();
  const { tab, anchor } = settingsPlace(params, location.hash);
  const consoles = useConsolesStore((s) => s.consoles);
    // The link picks its console at the top, then the address drops it: left there, picking another
  // one would bring this one back.
  const requested = params.get("console");
  const selected = useSelectedAddr();
  useEffect(() => {
    if (tab !== "ps4" || !requested) return;
    if (requested !== selected && consoles.some((c) => c.addr === requested)) useConsolesStore.getState().select(requested);
    setParams({ tab: "ps4" }, { replace: true });
  }, [tab, requested, selected, consoles, setParams]);
  const ps4 = settingsConsole(requested, consoles, selected);
  const several = consoles.length > 1;
  const root = useRef<HTMLDivElement>(null);
  useScrollToSection(root, anchor, location.key);

  // An address that names a section shows it, not a search left from before.
  const [search, setSearch] = useState({ text: "", at: "" });
  const query = anchor && search.at !== location.key ? "" : search.text;
  const searching = query.trim() !== "";
  const groups = useMemo(() => [...appGroups(several), ...(ps4 ? ps4Groups(ps4) : [])], [ps4, several]);
  const shown = useMemo(
    () =>
      searching
        ? groups
            .map((g) => ({
              ...g,
              entries: g.entries.filter((e) =>
                settingsMatches(query, [tr(e.titleKey), t("en", e.titleKey), tr(g.titleKey), tr(`settings_tab_${g.tab}`), ...(e.words ?? []), ...(e.alsoKeys ?? []).map((k) => tr(k))]),
              ),
            }))
            .filter((g) => g.entries.length > 0)
        : groups.filter((g) => g.tab === tab),
    [groups, query, searching, tab, tr],
  );

  // About is a page of its own (Help).
  if (params.get("tab") === "about") return <Navigate to="/faq?tab=about" replace />;

  return (
    <div className="app-page">
      <PageHeader title={tr("nav_settings")} description={tr("settings_intro")} />
      <div className="mb-4 empty:hidden">
        <UpdateRow />
      </div>
      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <Tabs
          tabs={[
            { id: "app", label: tr("settings_tab_app"), icon: AppWindow },
            { id: "ps4", label: tr("settings_tab_ps4"), icon: Gamepad2 },
          ]}
          value={tab}
          onChange={(id) => {
            setSearch({ text: "", at: "" });
            setParams(id === "ps4" ? { tab: "ps4" } : {}, { replace: true });
          }}
          ariaLabel={tr("nav_settings")}
          idPrefix="settings"
          panelId="settings-panel"
        />
        <div className="w-full sm:w-56">
          <Input
            type="search"
            aria-label={tr("settings_search")}
            placeholder={tr("settings_search")}
            leftIcon={<Search size={14} aria-hidden />}
            className="max-md:min-h-11"
            value={query}
            onChange={(e) => setSearch({ text: e.target.value, at: location.key })}
          />
        </div>
      </div>
      <div
        ref={root}
        id="settings-panel"
        role="tabpanel"
        aria-labelledby={tabId("settings", tab)}
        className="grid w-full min-w-0 gap-4 md:grid-cols-2"
        data-testid={searching ? "settings-results" : `settings-${tab}`}
      >
        {!searching && tab === "ps4" && (
          <div className="min-w-0 md:col-span-2">
            {ps4 ? <Ps4Name console={ps4} /> : <NoPs4 />}
          </div>
        )}
        {searching && shown.length === 0 && (
          <div className="md:col-span-2">
            <EmptyState icon={Search} title={tr("settings_no_match")} />
          </div>
        )}
        {shown.flatMap((g) => [
          <GroupHeading key={`${g.tab}-${g.id}`} id={`settings-group-${g.id}`}>
            {searching ? `${tr(`settings_tab_${g.tab}`)} › ${tr(g.titleKey)}` : tr(g.titleKey)}
          </GroupHeading>,
          // A PS4's sections are its own: another one picked starts them afresh.
          ...g.entries.map((e) => {
            const key = g.tab === "ps4" ? `${e.id}-${ps4?.addr}` : e.id;
            return e.bare ? (
              <div key={key} id={`settings-${e.id}`} className="min-w-0 scroll-mt-4 md:col-span-2">
                {e.node}
              </div>
            ) : (
              <Section key={key} id={`settings-${e.id}`} title={tr(e.titleKey)} full={e.full || searching} badge={e.badge}>
                {e.node}
              </Section>
            );
          }),
        ])}
      </div>
    </div>
  );
}

/** Settings › App: this device's preferences and the choices that are the same for every console. */
function appGroups(several: boolean): Group[] {
  const tauri = isTauriEnv();
  const groups: Group[] = [
    {
      id: "general",
      tab: "app",
      titleKey: "settings_group_general",
      entries: [
        { id: "language", titleKey: "language", full: true, node: <LanguagePicker /> },
        { id: "theme", titleKey: "theme_title", words: ["dark", "light", "theme"], node: <ThemePicker /> },
        { id: "scale", titleKey: "ui_scale_title", words: ["size", "zoom", "font"], node: <TextSizePicker /> },
        ...(several
          ? [{ id: "switch", titleKey: "settings_console_switch", words: ["switch", "console", "page"], node: <ConsoleSwitchSetting /> }]
          : []),
        { id: "tv", titleKey: "tv_mode", words: ["tv", "controller", "couch"], node: <TvModeSettings /> },
        {
          id: "awake",
          titleKey: keepsScreenOnly() ? "keep_awake_mobile" : "keep_awake",
          words: ["awake", "sleep", "screen"],
          node: <KeepAwakeSettings />,
        },
        ...(tauri ? [] : [{ id: "secure", titleKey: "secure_conn_title", words: ["https", "certificate"], full: true, node: <SecureConnection /> }]),
        ...(tauri && isMobile() ? [{ id: "engine", titleKey: "settings_card_engine", full: true, node: <EngineBuiltIn /> }] : []),
        ...(engineUrlSettable()
          ? [{ id: "engine", titleKey: "settings_card_engine", words: ["engine", "url", "address", "docker", "restart"], full: true, node: <EngineSettings /> }]
          : []),
        { id: "minion-default", titleKey: "minion_title", words: ["minion", "browser", "new", "add"], full: true, node: <MinionDefaults /> },
        { id: "sidebar", titleKey: "sidebar_title", words: ["pin", "hide", "menu"], full: true, node: <SidebarSettings /> },
      ],
    },
    {
      id: "a11y",
      tab: "app",
      titleKey: "a11y_title",
      entries: [
        { id: "a11y", titleKey: "a11y_title", words: ["motion", "contrast", "accessibility", "transparency"], full: true, node: <AccessibilitySettings /> },
      ],
    },
    {
      id: "network",
      tab: "app",
      titleKey: "settings_group_network",
      entries: [
        {
          id: "playroom",
          titleKey: "room_title",
          words: ["play", "room", "friends", "invite", "router", "upnp", "port", "connection check"],
          full: true,
          node: (
            <div data-testid="play-room-settings">
              <PlayTogetherSettings />
            </div>
          ),
        },
        {
          id: "tailscale",
          titleKey: "tn_settings_title",
          words: ["tailscale", "headscale", "vpn", "away", "remote"],
          full: true,
          node: <TailscaleSettings />,
        },
      ],
    },
    {
      id: "uploads",
      tab: "app",
      titleKey: "settings_group_uploads",
      entries: [
        {
          id: "behavior",
          titleKey: "settings_card_upload_behavior",
          words: ["upload", "overwrite", "replace", "queue", "start", "resume", "check", "verify", "files", "list"],
          full: true,
          node: <UploadBehavior />,
        },
        { id: "speed", titleKey: "settings_card_upload_speed", words: ["upload", "speed", "limit"], full: true, node: <SpeedLimit /> },
        // A phone's own engine opens no .rar.
        ...(isPhoneApp()
          ? []
          : [
              {
                id: "archive_passwords",
                titleKey: "archive_pw_title",
                words: ["archive", "rar", "password", "unpack", "links"],
                full: true,
                node: <ArchivePasswords />,
              },
            ]),
      ],
    },
    {
      id: "files",
      tab: "app",
      titleKey: "settings_group_files_saves",
      entries: [
        { id: "start", titleKey: "start_folder_title", words: ["folder", "files", "start"], full: true, node: <StartFolder /> },
        { id: "system_files", titleKey: "settings_card_system_files", words: ["system", "download", "files", "read"], node: <SystemFiles /> },
        { id: "folder_sizes", titleKey: "settings_card_folder_sizes", words: ["folder", "size", "measure", "fresh"], node: <FolderSizesSetting /> },
      ],
    },
    {
      id: "notifications",
      tab: "app",
      titleKey: "notifications_title",
      entries: [
        {
          id: "notify",
          titleKey: "notifications_title",
          words: ["toast", "notification", "message", "bell", "keep", "days"],
          full: true,
          node: <NotificationSettings />,
        },
        {
          id: "alerts",
          titleKey: "alerts_title",
          words: ["alert", "phone", "push", "message", "ntfy", "discord", "telegram", "webhook", "quiet", "hot"],
          full: true,
          node: <AlertsSettings />,
        },
      ],
    },
    {
      id: "home-assistant",
      tab: "app",
      titleKey: "ha_title",
      entries: [
        {
          id: "homeassistant",
          titleKey: "ha_title",
          words: ["home assistant", "mqtt", "broker", "smart home", "wake", "rest", "temperature"],
          full: true,
          node: <HomeAssistantSettings />,
        },
      ],
    },
    {
      id: "window",
      tab: "app",
      titleKey: "settings_group_window",
      entries: [
        ...(trayPossible()
          ? [{ id: "tray", titleKey: "tray_title", words: ["tray", "menu bar", "close", "window"], full: true, node: <TraySettings /> }]
          : []),
        ...(linuxGraphicsPossible()
          ? [
              {
                id: "graphics",
                titleKey: "settings_card_linux_graphics",
                words: ["graphics", "gpu", "video", "decoding", "white", "blank", "linux"],
                full: true,
                node: <LinuxGraphicsSettings />,
              },
            ]
          : []),
      ],
    },
    {
      id: "updates",
      tab: "app",
      titleKey: "update_title",
      entries: [{ id: "updates", titleKey: "update_title", words: ["update", "version", "release", ...(tauri && !isIOS() ? UPDATE_FROM_WORDS : [])], alsoKeys: ["update_from_label"], full: true, node: <AppUpdates /> }],
    },
    {
      id: "data",
      tab: "app",
      titleKey: "settings_group_data",
      entries: [
        ...(tauri ? [{ id: "storage", titleKey: "storage", words: ["file", "json"], full: true, node: <SettingsFile /> }] : []),
        { id: "backup", titleKey: "backup_title", words: ["backup", "restore", "export"], full: true, node: <BackupSettings /> },
        {
          id: "artwork",
          titleKey: "settings_section_artwork_cache",
          words: ["artwork", "picture", "icon", "cover", "cache", "clear"],
          full: true,
          node: <ArtworkCache />,
        },
        { id: "reset", titleKey: "settings_section_reset", words: ["reset", "delete", "erase", "start over"], full: true, node: <ResetSettings /> },
      ],
    },
    {
      id: "automation",
      tab: "app",
      titleKey: "schedules_title",
      entries: [{ id: "schedules", titleKey: "schedules_title", words: ["automation", "schedule", "backup", "cleanup", "reminder", "wake", "install", "rest", "night"], full: true, node: <Automations /> }],
    },
    {
      id: "experimental",
      tab: "app",
      titleKey: "experimental_title",
      entries: [
        {
          id: "experimental",
          titleKey: "experimental_title",
          words: ["launch", "close", "experimental"],
          full: true,
          badge: <TriangleAlert className="h-4 w-4 text-[var(--color-warn)]" aria-hidden />,
          node: <ExperimentalSettings />,
        },
      ],
    },
  ];
  return groups.filter((g) => g.entries.length > 0);
}

/** Settings › This PS4: what belongs to the PS4 picked there. */
function ps4Groups(ps4: SavedConsole): Group[] {
  return [
    {
      id: "ps4-general",
      tab: "ps4",
      titleKey: "settings_group_general",
      entries: [
        { id: "minion", titleKey: "minion_title", words: ["minion", "phone", "browser", "internet browser", "network", "lan", "9133"], full: true, node: <MinionSettings addr={ps4.addr} /> },
        { id: "play-app", titleKey: "pa_title", words: ["play", "app", "install", "tv"], full: true, node: <PlayAppSection addr={ps4.addr} /> },
      ],
    },
    {
      id: "ps4-console",
      tab: "ps4",
      titleKey: "settings_group_console",
      entries: [
        {
          id: "connect",
          titleKey: "settings_card_console_connect",
          words: ["bring up", "automatic", "helper", "loader", "playlist", "reconnect", "update"],
          full: true,
          node: <Connecting addr={ps4.addr} />,
        },
        {
          id: "rest",
          titleKey: "settings_card_console_rest",
          words: ["rest", "sleep", "power", "awake", "standby"],
          full: true,
          node: <RestMode addr={ps4.addr} />,
        },
        {
          id: "ps4-tailscale",
          titleKey: "tn_title_ps4",
          words: ["tailscale", "headscale", "vpn", "away", "remote"],
          bare: true,
          node: <Ps4TailscaleSection addr={ps4.addr} />,
        },
      ],
    },
    {
      id: "ps4-uploads",
      tab: "ps4",
      titleKey: "settings_group_uploads",
      entries: [
        { id: "wake", titleKey: "settings_card_upload_behavior", words: ["wake", "upload", "rest"], full: true, node: <WakeToggle addr={ps4.addr} /> },
      ],
    },
    {
      id: "ps4-more",
      tab: "ps4",
      titleKey: "settings_group_ps4_elsewhere",
      entries: [
        {
          id: "elsewhere",
          titleKey: "settings_card_ps4_elsewhere",
          words: ["fan", "temperature", "connection", "wake"],
          full: true,
          node: <OnOtherScreens addr={ps4.addr} />,
        },
        {
          id: "own-ps4",
          titleKey: "own_ps4_title",
          words: ["sync", "share", "devices", "backup", "phone", "settings", "privacy"],
          full: true,
          node: <OwnPs4 addr={ps4.addr} />,
        },
        {
          id: "remove",
          titleKey: "settings_remove_ps4u_title",
          words: ["remove", "uninstall", "delete", "helper"],
          full: true,
          node: <RemovePs4Upload console={ps4} />,
        },
      ],
    },
  ];
}

/** PS4Upload Play on it: install, update, open, remove. */
function PlayAppSection({ addr }: { addr: string }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(addr);
  return light === "up" ? <PlayAppInstall host={addr} bare /> : <p className="text-xs text-[var(--color-muted)]">{tr("err_helper_not_running")}</p>;
}

/** The phone app's engine is inside it. */
function EngineBuiltIn() {
  const tr = useTr();
  return <p className="text-xs text-[var(--color-muted)]">{tr("engine_built_in_hint")}</p>;
}
