import { useState } from "react";
import { Link } from "react-router-dom";

import ferronLogo from "../assets/ferron.png";

const wallpapers = [
  "wallpaper.jpg",
  "wallpaper1.jpg",
  "wallpaper2.jpg",
];

const features = [
  {
    number: "01",
    title: "Scrollable tiling",
    description:
      "A horizontal workspace that grows with your windows and keeps them in a clear, navigable flow.",
  },
  {
    number: "02",
    title: "A native desktop",
    description:
      "A shell, launcher, lock screen, desktop widgets, settings, notifications, and desktop services designed to work together.",
  },
  {
    number: "03",
    title: "Built in the open",
    description:
      "An experimental Linux desktop written in Rust, built on Smithay, and developed in the open.",
  },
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
    title: "A desktop that fits together",
    description:
      "Adjust the dock and desktop while keeping the rest of the Ferron session close at hand.",
  },
  {
    src: "screenshots/rustyfiles.png",
    alt: "Ferron Files open beside Desktop and Dock settings",
    title: "Everyday desktop tools",
    description:
      "Ferron Files and the settings app share the same desktop and visual language.",
  },
  {
    src: "screenshots/settings.png",
    alt: "Ferron Settings wallpaper page shown over the desktop",
    title: "Settings for your session",
    description:
      "Manage appearance and saved wallpapers from Ferron's native settings app.",
  },
  {
    src: "screenshots/launcher.png",
    alt: "Ferron application launcher open over the desktop",
    title: "A launcher when you need it",
    description:
      "Open the launcher on demand and get back to your workspace just as quickly.",
  },
  {
    src: "screenshots/widgets.png",
    alt: "Ferron desktop with Calendar and Weather widgets, the notification center, and the Widgets settings page",
    title: "Widgets, wherever you work",
    description:
      "Place Calendar and Weather on the desktop or in the notification center, and add optional CPU or RAM meters to the top bar.",
  },
];

export default function Home() {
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

        <section className="border-b border-line bg-panel/60" aria-labelledby="os-title">
          <div className="mx-auto grid max-w-[1240px] items-center gap-8 px-5 py-14 sm:px-8 lg:grid-cols-[2fr_3fr] lg:gap-14 lg:px-12 lg:py-20">
            <div>
              <p className="text-xs font-semibold uppercase tracking-[0.18em] text-emphasis">
                Arch Linux · Live preview
              </p>
              <h2 id="os-title" className="mt-3 font-display text-4xl font-semibold tracking-tight sm:text-5xl">
                Ferron OS
              </h2>
              <p className="mt-4 max-w-lg leading-7 text-muted">
                We’re bringing Ferron Desktop and Arch Linux together so setup
                can carry through to your first login. Boot the live image to
                preview keyboard and Wi-Fi setup without installing to disk.
              </p>
              <Link to="/docs/ferron-os" className="mt-6 inline-flex items-center gap-2 font-medium text-emphasis hover:underline">
                Build and boot the ISO <span aria-hidden="true">→</span>
              </Link>
            </div>
            <img
              src={`${import.meta.env.BASE_URL}screenshots/os.png`}
              alt="Ferron OS welcome screen over the blurred Vernazza coastline"
              width={1920}
              height={1080}
              className="h-auto w-full rounded-2xl border border-white/10 shadow-2xl"
            />
          </div>
        </section>

        <section className="border-b border-line bg-bg">
          <div className="mx-auto grid max-w-[1240px] divide-y divide-line px-5 sm:px-8 md:grid-cols-3 md:divide-x md:divide-y-0 lg:px-12">
            {features.map((feature) => (
              <article
                key={feature.number}
                className="py-8 md:px-7 md:first:pl-0 md:last:pr-0 lg:py-10"
              >
                <span className="font-mono text-[11px] text-faint">
                  {feature.number}
                </span>
                <h2 className="mt-3 font-display text-xl font-medium tracking-tight">
                  {feature.title}
                </h2>
                <p className="mt-2 text-sm leading-6 text-muted">
                  {feature.description}
                </p>
              </article>
            ))}
          </div>
        </section>

        <section className="border-y border-line bg-panel/40">
          <div className="mx-auto max-w-[1240px] px-5 py-16 sm:px-8 md:py-24 lg:px-12">
            <div className="mb-9 flex flex-wrap items-end justify-between gap-5">
              <div>
                <p className="text-xs font-medium uppercase tracking-[0.18em] text-faint">
                  See Ferron in action
                </p>
                <h2 className="mt-3 max-w-xl font-display text-3xl font-semibold leading-tight tracking-[-0.04em] sm:text-4xl">
                  A closer look at the desktop.
                </h2>
              </div>
              <Link
                to="/docs/introduction"
                className="inline-flex items-center gap-2 text-sm font-medium text-ink transition-colors hover:text-muted"
              >
                Explore the documentation <span aria-hidden="true">→</span>
              </Link>
            </div>

            <div className="grid gap-5 md:grid-cols-12">
              {desktopPreviews.map((preview, index) => (
                <article
                  key={preview.src}
                  className={`overflow-hidden rounded-xl border border-line bg-panel ${
                    index === 4
                      ? "md:col-span-12"
                      : index === 0 || index === 3
                        ? "md:col-span-7"
                        : "md:col-span-5"
                  }`}
                >
                  <img
                    src={`${import.meta.env.BASE_URL}${preview.src}`}
                    alt={preview.alt}
                    loading="lazy"
                    className="aspect-[16/10] w-full object-cover"
                  />
                  <div className="p-5 sm:p-6">
                    <h3 className="font-display text-lg font-medium">
                      {preview.title}
                    </h3>
                    <p className="mt-2 max-w-xl text-sm leading-6 text-muted">
                      {preview.description}
                    </p>
                  </div>
                </article>
              ))}
            </div>
          </div>
        </section>

        <section className="mx-auto grid max-w-[1240px] gap-10 px-5 py-16 sm:px-8 md:grid-cols-[0.8fr_1.2fr] md:gap-16 md:py-24 lg:px-12">
          <div>
            <p className="text-xs font-medium uppercase tracking-[0.18em] text-faint">
              One cohesive desktop
            </p>
            <h2 className="mt-4 max-w-md font-display text-3xl font-semibold leading-tight tracking-[-0.04em] sm:text-4xl">
              The pieces of Ferron, working together.
            </h2>
            <p className="mt-5 max-w-md text-sm leading-7 text-muted">
              Ferron brings its compositor and desktop tools together as one
              actively developed project. Each component has a clear role, from
              arranging windows to managing the session.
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
