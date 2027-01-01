import { Link } from "react-router-dom";

import DocPage from "../../components/docs/DocPage";
import { FeatureGrid, Note, ScreenshotFigure, Section } from "../../components/docs/Content";

const sections = [
  { id: "overview", title: "Overview" },
  { id: "desktop", title: "The desktop" },
  { id: "in-development", title: "In development" },
];

const features = [
  {
    number: "01",
    title: "Scrollable tiling",
    description:
      "Arrange windows in columns across a horizontal workspace. Adding a window does not resize its neighbors.",
  },
  {
    number: "02",
    title: "Ferron Settings",
    description:
      "A native settings application built with CPUI for appearance, wallpaper, Wi-Fi, display, notifications, and more.",
  },
  {
    number: "03",
    title: "On-demand launcher",
    description:
      "Open the launcher with Super+Space. Its process starts when requested and exits when closed.",
  },
  {
    number: "04",
    title: "Integrated shell",
    description:
      "A compact shell bar, desktop widgets, notification center, desktop notifications, and a graphical fingerprint prompt work with the compositor.",
  },
  {
    number: "05",
    title: "Ferron Files",
    description:
      "A Linux file manager that follows Ferron Settings appearance and integrates with the desktop dock.",
  },
  {
    number: "06",
    title: "Widgets and usage meters",
    description:
      "Place Calendar and Weather on the desktop or in the notification center, and add optional CPU and RAM usage meters to the top bar.",
  },
];

export default function Introduction() {
  return (
    <DocPage
      eyebrow="Getting started"
      title="Ferron Desktop and Ferron OS"
      description="Build a Wayland session on your current Linux system or explore the graphical installer in our Arch-based live image."
      sections={sections}
    >
      <Section id="overview" index="01" title="Overview">
        <p>
          Ferron Desktop brings scrollable tiling, a shell and native settings
          together in a Rust project built on Smithay. Our goal is to support all
          Linux distributions. Today, dependencies and installation steps vary.
        </p>
        <p>
          Ferron OS combines this desktop with Arch Linux so we can integrate boot,
          device setup and the first desktop session. The live preview currently
          includes custom disk layouts, personalization and a final review.
        </p>
        <div className="flex flex-wrap gap-3">
          <Link
            to="/docs/installation"
            className="inline-flex items-center gap-2 rounded-md bg-ink px-4 py-2.5 text-sm font-medium text-bg transition-opacity hover:opacity-85"
          >
            Install Ferron Desktop
            <span aria-hidden="true">→</span>
          </Link>
          <Link
            to="/docs/ferron-os"
            className="inline-flex items-center gap-2 rounded-md border border-line px-4 py-2.5 text-sm text-muted transition-colors hover:bg-panel hover:text-ink"
          >
            Try Ferron OS
          </Link>
        </div>
        <Note>
          Use a test machine or a separate user account when trying an in-progress
          desktop session. The installer changes your session setup and installs
          system components.
        </Note>
      </Section>

      <Section id="desktop" index="02" title="The desktop">
        <div className="space-y-4">
          <ScreenshotFigure
            src="settings.png"
            alt="Ferron Settings wallpaper page over the active desktop"
            caption="Ferron Settings is built with CPUI. The Wallpaper page manages the current background and saved wallpapers."
          />
          <ScreenshotFigure
            src="rustyfiles.png"
            alt="Ferron Files open beside Ferron Desktop & Dock settings on the Ferron desktop"
            caption="Ferron Files running alongside Desktop & Dock settings."
          />
          <ScreenshotFigure
            src="widgets.png"
            alt="Ferron desktop with Calendar and Weather widgets, the notification center, and the Widgets settings page"
            caption="Calendar and Weather widgets can sit on the desktop or in the notification center and are configured from Ferron Settings."
          />
          <div className="grid gap-4 md:grid-cols-2">
            <ScreenshotFigure
              src="launcher.png"
              alt="Ferron launcher opened over the desktop"
              caption="The launcher appears on demand; its process runs only while the launcher is open."
            />
            <ScreenshotFigure
              src="launcher.gif"
              alt="Animated preview of opening and using the Ferron launcher"
              caption="Launcher interaction preview."
            />
            <ScreenshotFigure
              src="notification.png"
              alt="A Ferron desktop notification banner"
              caption="Desktop notifications use Ferron's notification service."
            />
            <ScreenshotFigure
              src="sudopopup.png"
              alt="A graphical fingerprint prompt while sudo waits in a terminal"
              caption="When fingerprint authentication is requested, Ferron can show a graphical prompt while the original sudo command remains in the terminal."
            />
          </div>
        </div>
        <FeatureGrid items={features} />
      </Section>

      <Section id="in-development" index="03" title="Still in development">
        <p>
          Ferron is changing quickly and is not complete. Expect rough edges,
          missing features, and setup details that may differ between revisions.
          Read the installation guide before building, and check the repository
          for the latest source and known requirements.
        </p>
      </Section>
    </DocPage>
  );
}
