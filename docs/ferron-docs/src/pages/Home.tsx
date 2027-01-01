import { useState } from "react";
import { Link } from "react-router-dom";

import ferronLogo from "../assets/ferron.png";

import InstallerSteps from "../components/docs/InstallerSteps";

const wallpapers = [
  "wallpaper.jpg",
  "wallpaper1.jpg",
  "wallpaper2.jpg",
];

const components = [
  ["Compositor", "Windows, workspaces, input, and Wayland composition."],
  ["Ferron Shell", "The top bar, dock, launcher, lock screen, notifications, and desktop widgets."],
  ["Settings", "Appearance, wallpaper, display, network, and account controls."],
  ["Desktop services", "Session integrations and background desktop features."],
];

const desktopPreviews = [
  {
    src: "screenshots/fullpagewithdockandsettings.png",
    alt: "Ferron Desktop and Dock settings open above the application dock",
    title: "Dock",
    description:
      "Adjust the dock and desktop while keeping the rest of the Ferron session close at hand.",
  },
  {
    src: "screenshots/rustyfiles.png",
    alt: "Ferron Files open beside Desktop and Dock settings",
    title: "Files",
    description:
      "Ferron Files and the settings app share the same desktop and visual language.",
  },
  {
    src: "screenshots/settings.png",
    alt: "Ferron Settings wallpaper page shown over the desktop",
    title: "Settings",
    description:
      "Manage appearance and saved wallpapers from Ferron's native settings app.",
  },
  {
    src: "screenshots/launcher.png",
    alt: "Ferron application launcher open over the desktop",
    title: "Launcher",
    description:
      "Open the launcher on demand and get back to your workspace just as quickly.",
  },
  {
    src: "screenshots/widgets.png",
    alt: "Ferron desktop with Calendar and Weather widgets, the notification center, and the Widgets settings page",
    title: "Widgets",
    description:
      "Place Calendar and Weather on the desktop or in the notification center, and add optional CPU or RAM meters to the top bar.",
  },
];

export default function Home() {
  const [preview, setPreview] = useState(desktopPreviews[0]);

  const [wallpaper] = useState(
    () => wallpapers[Math.floor(Math.random() * wallpapers.length)],
  );

  return (
    <div className="min-h-screen overflow-hidden bg-bg text-ink">
      <main>
      <section className="hero-wallpaper relative isolate flex min-h-[75svh] flex-col overflow-hidden">
        <div className="absolute inset-0 -z-20" aria-hidden="true">
          <img
            src={`${import.meta.env.BASE_URL}${wallpaper}`}
            alt=""
            fetchPriority="high"
            className="size-full object-cover object-center"
          />
        </div>
        <div className="hero-wallpaper-shade pointer-events-none absolute inset-0 -z-10" />

        <header className="relative z-10 border-b border-white/15">
          <div className="mx-auto flex h-[76px] max-w-[1320px] items-center justify-between px-5 sm:px-8 lg:px-12">
            <Link to="/" className="flex items-center gap-3" aria-label="Ferron home">
              <img src={ferronLogo} alt="" className="size-9 object-contain" />
              <span className="font-display text-sm font-semibold tracking-[0.16em]">
                FERRON
              </span>
            </Link>

            <nav aria-label="Main navigation" className="flex items-center gap-4 sm:gap-7">
              <Link
                to="/docs/introduction"
                className="text-sm text-white/75 transition-colors hover:text-white"
              >
                Documentation
              </Link>
              <a
                href="https://github.com/jeganxthan/Ferron"
                target="_blank"
                rel="noreferrer"
                className="text-sm text-white/75 transition-colors hover:text-white"
              >
                GitHub <span aria-hidden="true">↗</span>
              </a>
            </nav>
          </div>
        </header>

        <div className="relative z-10 mx-auto flex w-full max-w-[1320px] flex-1 items-end px-5 pb-12 pt-20 sm:px-8 sm:pb-16 lg:px-12 lg:pb-[5.5rem]">
          <div className="max-w-[780px]">
            <p className="mb-5 inline-flex items-center gap-2 rounded-full border border-white/25 bg-black/20 px-3.5 py-1.5 text-[10px] font-medium uppercase tracking-[0.18em] text-white/85 backdrop-blur-md sm:text-xs">
              <span className="size-1.5 rounded-full bg-white" />
              Linux · Wayland · In development
            </p>
            <h1 className="max-w-[760px] font-display text-5xl font-semibold leading-[0.98] tracking-[-0.06em] text-white drop-shadow-[0_3px_24px_rgba(0,0,0,0.38)] sm:text-7xl lg:text-[6.5rem]">
              Ferron Desktop
            </h1>
            <p className="mt-6 max-w-2xl text-base leading-7 text-white/85 drop-shadow-[0_2px_12px_rgba(0,0,0,0.5)] sm:text-lg sm:leading-8">
              Arrange windows in scrollable columns and make the desktop your own.
              We’re building Ferron for Linux distributions everywhere, starting
              with a source install and our own Arch-based Ferron OS preview.
            </p>

            <div className="mt-8 flex flex-wrap items-center gap-3">
              <Link
                to="/docs/installation"
                className="inline-flex min-h-12 items-center gap-2 rounded-md bg-white px-5 text-sm font-semibold text-[#111411] shadow-lg shadow-black/20 transition hover:bg-white/90"
              >
                Install Ferron Desktop <span aria-hidden="true">→</span>
              </Link>
              <Link
                to="/docs/ferron-os"
                className="inline-flex min-h-12 items-center gap-2 rounded-md border border-white/45 bg-black/15 px-5 text-sm font-medium text-white backdrop-blur-sm transition hover:bg-white/10"
              >
                Try Ferron OS
              </Link>
            </div>

            <p className="mt-7 text-xs tracking-wide text-white/70">
              Built with Rust <span className="px-2 text-white/45">/</span>
              Powered by Smithay <span className="px-2 text-white/45">/</span>
              Open source
            </p>
          </div>
        </div>
      </section>

        <section aria-labelledby="os-title" className="mx-auto max-w-[1280px] px-5 pb-14 sm:px-8 lg:px-12">
          <div className="grid items-center gap-10 py-12 sm:py-16 lg:grid-cols-[4fr_6fr] lg:gap-14 lg:py-24">
            <div className="intro-copy">
              <p className="text-xs font-medium uppercase tracking-[0.17em] text-emphasis">
                Arch Linux · x86_64 live preview
              </p>
              <h2 id="os-title" className="mt-5 text-[clamp(3rem,7.2vw,5.8rem)] font-semibold leading-none tracking-[-0.065em]">
                Ferron OS
              </h2>
              <p className="mt-5 max-w-xl text-base leading-7 text-muted sm:text-lg sm:leading-8">
                Ferron Desktop meets Arch Linux. Boot the live image and try the
                graphical installer from the welcome screen through the final review.
              </p>
              <div className="mt-7 flex flex-wrap gap-3 text-sm font-medium">
                <Link to="/docs/ferron-os" className="landing-action rounded-full bg-ink px-5 py-3 text-bg">
                  Build the ISO <span aria-hidden="true">→</span>
                </Link>
                <a href="#desktop" className="landing-action rounded-full border border-white/20 px-5 py-3">
                  Explore Desktop
                </a>
              </div>
            </div>
            <Link to="/docs/ferron-os" className="os-cover block rounded-2xl" aria-label="Explore the Ferron OS installer guide">
              <img
                src={`${import.meta.env.BASE_URL}screenshots/os.png`}
                alt="Ferron OS welcome card over the blurred Vernazza coast"
                width={1920}
                height={1080}
                loading="lazy"
                className="w-full rounded-2xl border border-white/15 shadow-2xl"
              />
            </Link>
          </div>
          <InstallerSteps />
          <p className="mt-6 text-sm text-faint">Review your choices before leaving the preview. No disks are changed or users created.</p>
        </section>

        <section id="desktop" className="border-y border-line bg-panel/50">
          <div className="mx-auto max-w-[1240px] px-5 py-16 sm:px-8 lg:px-12 lg:py-20">
            <div className="flex flex-wrap items-end justify-between gap-5">
              <div className="max-w-2xl">
                <p className="text-xs uppercase tracking-[0.17em] text-emphasis">Wayland · Rust · Smithay</p>
                <h2 className="mt-4 text-4xl font-semibold tracking-tight sm:text-5xl">Ferron Desktop</h2>
                <p className="mt-4 leading-7 text-muted">
                  Keep your Linux distribution and add a scrollable tiling desktop.
                  We aim to support every distribution. For now, build from source
                  and check the dependencies for your system.
                </p>
              </div>
              <Link to="/docs/installation" className="font-medium text-emphasis hover:underline">Install Ferron Desktop →</Link>
            </div>
            <div role="group" aria-label="Desktop screenshots" className="mt-9 flex flex-wrap gap-2">
              {desktopPreviews.map((item) => (
                <button
                  key={item.src}
                  type="button"
                  aria-pressed={preview === item}
                  onClick={() => setPreview(item)}
                  className="rounded-full border border-line px-4 py-2 text-sm text-muted hover:bg-white/10 aria-pressed:bg-ink aria-pressed:text-bg"
                >
                  {item.title}
                </button>
              ))}
            </div>
            <figure className="mt-5">
              <div className="overflow-hidden rounded-2xl border border-line bg-black">
                <img
                  key={preview.src}
                  src={`${import.meta.env.BASE_URL}${preview.src}`}
                  alt={preview.alt}
                  loading="lazy"
                  className="desktop-shot aspect-[16/10] w-full object-contain"
                />
              </div>
              <figcaption aria-live="polite" className="mt-4 text-sm text-muted">{preview.description}</figcaption>
            </figure>
          </div>
        </section>

        <section className="mx-auto grid max-w-[1240px] gap-10 px-5 py-16 sm:px-8 md:grid-cols-[0.8fr_1.2fr] md:gap-16 md:py-24 lg:px-12">
          <div>
            <p className="text-xs font-medium uppercase tracking-[0.18em] text-faint">
              Architecture
            </p>
            <h2 className="mt-4 max-w-md font-display text-3xl font-semibold leading-tight tracking-[-0.04em] sm:text-4xl">
              Inside Ferron Desktop
            </h2>
            <p className="mt-5 max-w-md text-sm leading-7 text-muted">
              See how the compositor arranges windows, how the shell draws its
              controls and where background services fit in.
            </p>
            <Link
              to="/docs/architecture"
              className="mt-6 inline-flex items-center gap-2 text-sm font-medium text-ink transition-colors hover:text-muted"
            >
              Read how it works <span aria-hidden="true">→</span>
            </Link>
          </div>

          <div className="grid gap-px overflow-hidden rounded-xl border border-line bg-line sm:grid-cols-2">
            {components.map(([title, description], index) => (
              <article
                key={title}
                className="bg-panel p-5 sm:p-6"
              >
                <span className="font-mono text-[11px] text-faint">
                  0{index + 1}
                </span>
                <h3 className="mt-4 font-display text-lg font-medium">{title}</h3>
                <p className="mt-2 text-sm leading-6 text-muted">{description}</p>
              </article>
            ))}
          </div>
        </section>

        <section className="border-y border-line bg-panel/60">
          <div className="mx-auto grid max-w-[1240px] items-center gap-8 px-5 py-12 sm:px-8 md:grid-cols-[1fr_auto] md:py-14 lg:px-12">
            <div>
              <p className="text-xs font-medium uppercase tracking-[0.18em] text-faint">
                A work in progress
              </p>
              <h2 className="mt-3 font-display text-2xl font-semibold tracking-tight">
                Help test Ferron Desktop and Ferron OS.
              </h2>
              <p className="mt-3 max-w-3xl text-sm leading-6 text-muted">
                Features, installation, and interfaces are still changing.
                Explore the source and build it in a test environment before
                using it as your daily desktop.
              </p>
            </div>
            <a
              href="https://github.com/jeganxthan/Ferron"
              target="_blank"
              rel="noreferrer"
              className="inline-flex min-h-11 items-center justify-center gap-2 justify-self-start rounded-md border border-line px-5 text-sm font-medium transition-colors hover:bg-white/5 md:justify-self-end"
            >
              View source on GitHub <span aria-hidden="true">↗</span>
            </a>
          </div>
        </section>
      </main>

      <footer className="mx-auto flex max-w-[1240px] flex-wrap items-center justify-between gap-4 px-5 py-7 text-xs text-faint sm:px-8 lg:px-12">
        <span>Ferron Desktop · Ferron OS</span>
        <div className="flex items-center gap-5">
          <Link
            to="/docs/introduction"
            className="text-muted transition-colors hover:text-ink"
          >
            Documentation
          </Link>
          <a
            href="https://github.com/sponsors/jeganxthan"
            target="_blank"
            rel="noreferrer"
            className="text-muted transition-colors hover:text-ink"
          >
            Support Ferron
          </a>
        </div>
      </footer>
    </div>
  );
}
