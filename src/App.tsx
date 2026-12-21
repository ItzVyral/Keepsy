import { AnimatePresence, MotionConfig, motion } from "framer-motion";
import { useEffect, type ReactNode } from "react";
import { CommandPalette, DynamicBackground, Sidebar, Titlebar } from "./components/Shell";
import { ConfirmHost, ease, Logo, Toaster } from "./components/ui";
import { DetailSheet } from "./components/DetailSheet";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { Onboarding } from "./components/Onboarding";
import { useEvent } from "./lib/hooks";
import { applyTheme } from "./lib/theme";
import { useApp, type RouteName } from "./stores/app";
import type { Notice } from "./bindings/Notice";
import Dashboard from "./pages/Dashboard";
import Explore from "./pages/Explore";
import Search from "./pages/Search";
import Library from "./pages/Library";
import { Favorites, History } from "./pages/Collections";
import Downloads from "./pages/Downloads";
import Indexers from "./pages/Indexers";
import Clients from "./pages/Clients";
import Subtitles from "./pages/Subtitles";
import Automations from "./pages/Automations";
import Calendar from "./pages/Calendar";
import Stats from "./pages/Stats";
import Logs from "./pages/Logs";
import SettingsPage from "./pages/Settings";
import Extensions from "./pages/Extensions";

function renderRoute(name: RouteName, params?: Record<string, string>): ReactNode {
  switch (name) {
    case "home": return <Dashboard />;
    case "explore": return <Explore />;
    case "search": return <Search initial={params?.q} />;
    case "library": return <Library kind="all" />;
    case "movies": return <Library kind="movie" />;
    case "series": return <Library kind="tv" />;
    case "anime": return <Library kind="anime" />;
    case "favorites": return <Favorites />;
    case "history": return <History />;
    case "downloads": return <Downloads mode="active" />;
    case "queue": return <Downloads mode="queue" />;
    case "download-history": return <Downloads mode="history" />;
    case "indexers": return <Indexers />;
    case "clients": return <Clients />;
    case "subtitles": return <Subtitles />;
    case "automations": return <Automations />;
    case "calendar": return <Calendar />;
    case "stats": return <Stats />;
    case "logs": return <Logs />;
    case "settings": return <SettingsPage tab={params?.tab} />;
    case "extensions": return <Extensions />;
  }
}

export default function App() {
  const settings = useApp((s) => s.settings);
  const backdrop = useApp((s) => s.backdrop);
  const route = useApp((s) => s.route);
  const loadSettings = useApp((s) => s.loadSettings);
  const toast = useApp((s) => s.toast);

  useEffect(() => {
    loadSettings().catch((e) => toast({ kind: "error", title: "Chargement des préférences impossible", message: String(e?.message ?? e) }));
  }, [loadSettings, toast]);

  useEffect(() => applyTheme(settings, backdrop), [settings, backdrop]);

  useEvent<Notice>("keepsy://notify", (n) => toast({ kind: n.kind as "info", title: n.title, message: n.message }));

  // Global keyboard shortcuts
  useEffect(() => {
    const h = (e: KeyboardEvent) => {
      const st = useApp.getState();
      const typing = (e.target as HTMLElement)?.closest("input, textarea, select");
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        st.setPalette(!st.paletteOpen);
      } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") {
        e.preventDefault();
        st.saveSettings((s) => ({ ...s, general: { ...s.general, sidebarCollapsed: !s.general.sidebarCollapsed } }));
      } else if ((e.ctrlKey || e.metaKey) && e.key === ",") {
        e.preventDefault();
        st.go("settings");
      } else if (e.altKey && e.key === "ArrowLeft") {
        st.goBack();
      } else if (!typing && e.key === "/") {
        e.preventDefault();
        st.setPalette(true);
      } else if (!typing && (e.ctrlKey || e.metaKey) && /^[1-6]$/.test(e.key)) {
        e.preventDefault();
        const map: RouteName[] = ["home", "explore", "search", "library", "downloads", "settings"];
        st.go(map[Number(e.key) - 1]);
      }
    };
    window.addEventListener("keydown", h);
    return () => window.removeEventListener("keydown", h);
  }, []);

  if (!settings) {
    return (
      <div style={{ height: "100vh", display: "grid", placeItems: "center" }}>
        <Logo size={64} animated />
      </div>
    );
  }

  const motionPref = settings.general.animations === "off" ? "always" : settings.general.animations === "on" ? "never" : "user";

  return (
    <MotionConfig reducedMotion={motionPref}>
      <DynamicBackground />
      <div className="bg-grain" />
      <div className={`shell ${settings.general.sidebarCollapsed ? "collapsed" : ""}`}>
        <Titlebar />
        <Sidebar />
        <main className="main">
          <AnimatePresence mode="wait">
            <motion.div
              key={route.name + JSON.stringify(route.params ?? {})}
              initial={{ opacity: 0, y: 10 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -6 }}
              transition={{ duration: 0.28, ease }}
            >
              <ErrorBoundary key={route.name} label={route.name}>{renderRoute(route.name, route.params)}</ErrorBoundary>
            </motion.div>
          </AnimatePresence>
        </main>
      </div>
      <DetailSheet />
      <CommandPalette />
      <ConfirmHost />
      <Toaster />
      {!settings.general.onboardingDone && <Onboarding />}
    </MotionConfig>
  );
}
