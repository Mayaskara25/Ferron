import DocPage from "../../components/docs/DocPage";
import {
  FeatureGrid,
  MetricGrid,
  Note,
  ScreenshotFigure,
  Section,
} from "../../components/docs/Content";

const sections = [
  { id: "components", title: "Desktop components" },
  { id: "rendering", title: "Rendering model" },
  { id: "dock-settings", title: "Dock and settings" },
  { id: "widgets", title: "Widgets and top bar" },
  { id: "memory", title: "Reported memory use" },
  { id: "authentication", title: "Authentication and notifications" },
];

const components = [
  {
    number: "01",
    title: "Compositor",
    description:
      "A Smithay-based Wayland compositor responsible for window management, input, displays, and final surface composition.",
  },
  {
    number: "02",
    title: "Shell and launcher",
    description:
      "The shell provides the top bar, dock, notification center, lock screen, and desktop widgets; the launcher runs as a separate process only while it is open.",
  },
  {
    number: "03",
    title: "CPUI Settings",
    description:
      "A native CPUI application for appearance, wallpaper, Wi-Fi, display, credentials, notifications, and sound.",
  },
  {
    number: "04",
    title: "Desktop services",
    description:
      "Separate services support wallpaper updates, notifications, application discovery, and session integration.",
  },
];

const memory = [
  {
    value: "~4.5 MB",
    label: "Wallpaper",
    detail: "Reported process footprint for the wallpaper component.",
  },
  {
    value: "16 MB",
    label: "Launcher",
    detail: "The launcher is started on demand and runs only while its window is open.",
  },
  {
    value: "~40 MB",
    label: "Top bar, dock, notification center, and widgets",
    detail:
      "Approximate combined footprint for the persistent shell surfaces, notification center, and widgets.",
  },
];

export default function Architecture() {
  return (
    <DocPage
      eyebrow="Reference"
      title="How Ferron fits together"
      description="Ferron separates window management, desktop surfaces, settings, and supporting services into cooperating processes."
      sections={sections}
    >
      <Section id="components" index="01" title="Desktop components">
        <p>
          Ferron Desktop runs as a Wayland session on Linux. Ferron OS also uses the compositor for its dedicated installer session. The compositor owns the Wayland session. The shell,
          launcher, settings application, and services connect to it as clients.
        </p>
        <FeatureGrid items={components} />
      </Section>

      <Section id="rendering" index="02" title="CPU drawing, compositor effects">
        <p>
          The shell bar rasterizes its UI on the CPU into compact Wayland
          shared-memory buffers. The compositor handles surface composition and
          can apply background blur to requested regions. Ferron Settings is a
          separate native application built with CPUI; it does not render the
          shell bar.
        </p>
        <div className="grid gap-3 sm:grid-cols-3">
          {[
            ["Shell", "Draws bar controls, widgets, and surface pixels"],
            ["Wayland", "Shares buffers and effect regions"],
            ["Compositor", "Composes surfaces and background effects"],
          ].map(([title, detail], index) => (
            <div key={title} className="rounded-lg border border-line bg-panel p-5">
              <span className="font-mono text-xs text-faint">0{index + 1}</span>
              <h3 className="mt-3 text-sm font-medium text-ink">{title}</h3>
              <p className="mt-1 text-xs leading-6 text-muted">{detail}</p>
            </div>
          ))}
        </div>
      </Section>

      <Section id="dock-settings" index="03" title="Dock and desktop settings">
        <p>
          The dock keeps pinned applications available when they are closed,
          while running unpinned apps appear temporarily. In Desktop &amp; Dock
          settings, search installed applications to add pins, remove pins, and
          adjust dock size or auto-hide behavior. The dock overlays the desktop
          rather than reserving workspace space.
        </p>
        <div className="grid gap-4 md:grid-cols-2">
          <ScreenshotFigure
            src="dock.png"
            alt="Ferron dock showing pinned apps and running-app indicators"
            caption="Pinned applications stay in the dock; running apps are indicated at their icons."
          />
          <ScreenshotFigure
            src="fullpagewithdockandsettings.png"
            alt="Ferron Desktop and Dock settings shown with the dock visible below"
            caption="Manage dock pins and appearance from the CPUI settings page."
          />
        </div>
      </Section>

      <Section id="widgets" index="04" title="Widgets and top bar add-ons">
        <p>
          Ferron includes Calendar and Weather widgets. From Settings → Widgets,
          each widget can be shown on the desktop, in the notification center,
          or both. Desktop widgets can be dragged to a new position, and their
          positions are remembered between sessions.
        </p>
        <p>
          Weather displays current conditions in °C from Open-Meteo and sends
          the configured city only while weather widgets are enabled. Forecasts
          refresh on demand rather than through a resident weather service.
          CPU and RAM usage meters are optional top bar add-ons available from
          Settings → Top Bar; they are drawn by the shell and read
          <code className="font-mono text-ink">/proc/stat</code> and{" "}
          <code className="font-mono text-ink">/proc/meminfo</code> directly.
        </p>
        <ScreenshotFigure
          src="widgets.png"
          alt="Ferron desktop with Calendar and Weather widgets, the notification center, and the Widgets settings page"
          caption="Calendar and Weather widgets can be placed on the desktop or in the notification center, with previews and placement controls in Ferron Settings."
        />
        <Note>
          The top-bar RAM meter shows system-wide memory use from{" "}
          <code className="font-mono text-ink">/proc/meminfo</code>, not Ferron's
          own process footprint.
        </Note>
      </Section>

      <Section id="memory" index="05" title="Reported process memory">
        <p>
          These approximate process-memory figures are a rough runtime
          snapshot, not benchmark results, a memory limit, or the total memory
          use of a Ferron session. The top bar, dock, notification center, and
          desktop widgets share the shell process, and the optional CPU and RAM
          meters run inside that same process. Actual usage varies with builds,
          runtime state, display size, widgets, and workload. Ferron is still
          in active development, so these figures can change.
        </p>
        <MetricGrid items={memory} />
        <ScreenshotFigure
          src="launcher.gif"
          alt="Animated preview of the Ferron launcher opening"
          caption="The launcher is created when opened rather than kept running in the background."
        />
      </Section>

      <Section id="authentication" index="06" title="Authentication and notifications">
        <p>
          Ferron can display desktop notifications and a graphical fingerprint
          prompt during a sudo authentication flow. The prompt accompanies the
          command waiting in the terminal; it does not replace the original
          command or ask the graphical UI to run it.
        </p>
        <Note>
          Fingerprint prompts depend on the machine's configured PAM and
          fingerprint services. The terminal remains the place to inspect the
          command and use password authentication when needed.
        </Note>
        <div className="grid gap-4 md:grid-cols-2">
          <ScreenshotFigure
            src="notification.png"
            alt="Ferron desktop notification banner"
            caption="A desktop notification rendered by the Ferron notification component."
          />
          <ScreenshotFigure
            src="sudopopup.png"
            alt="Ferron fingerprint prompt displayed while sudo waits in a terminal"
            caption="A fingerprint verification prompt shown alongside the terminal's sudo request."
          />
          <ScreenshotFigure
            src="lockscreen.png"
            alt="Ferron lock screen with the time and PIN or password prompt"
            caption="The lock screen offers PIN or password entry and fingerprint unlock when configured."
          />
        </div>
      </Section>
    </DocPage>
  );
}
