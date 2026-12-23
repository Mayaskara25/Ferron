import { Link } from "react-router-dom";

import ferronLogo from "../assets/ferron.png";

const screenshot = `${import.meta.env.BASE_URL}screenshots/launcher.png`;

const features = [
  {
    number: "01",
    title: "Scrollable tiling",
    description:
      "Move across a workspace that grows with your windows, arranged in a horizontal flow.",
  },
  {
    number: "02",
    title: "Native desktop tools",
    description:
      "Explore a CPUI settings app, an on-demand launcher, shell bar, and desktop services.",
  },
  {
    number: "03",
    title: "Built in the open",
    description:
      "Ferron is an experimental Wayland desktop, actively developed in Rust and still taking shape.",
  },
];

export default function Home() {
  return (
    <div className="min-h-screen overflow-hidden bg-bg text-ink">
      <header className="border-b border-line">
        <div className="mx-auto flex h-[72px] max-w-[1240px] items-center justify-between px-5 sm:px-8 lg:px-12">
          <Link to="/" className="flex items-center gap-3" aria-label="Ferron home">
            <img src={ferronLogo} alt="" className="size-9 object-contain" />
            <span className="font-display text-base font-semibold tracking-[0.12em]">
              FERRON
            </span>
          </Link>

          <nav aria-label="Main navigation" className="flex items-center gap-3 sm:gap-6">
            <Link
              to="/docs/introduction"
              className="text-sm text-muted transition-colors hover:text-ink"
            >
              Documentation
            </Link>
            <a
              href="https://github.com/jeganxthan/Ferron"
              target="_blank"
              rel="noreferrer"
              className="hidden items-center gap-1.5 text-sm text-muted transition-colors hover:text-ink sm:inline-flex"
            >
              GitHub <span aria-hidden="true">↗</span>
            </a>
          </nav>
        </div>
      </header>

      <main>
        <section className="mx-auto grid max-w-[1240px] items-center gap-12 px-5 pb-16 pt-16 sm:px-8 sm:pt-20 lg:grid-cols-[0.88fr_1.12fr] lg:gap-16 lg:px-12 lg:pb-24 lg:pt-24">
          <div className="relative z-10">
            <p className="mb-6 inline-flex items-center gap-2 rounded-full border border-line bg-panel px-3 py-1.5 text-[10px] font-medium uppercase tracking-[0.15em] text-muted">
              <span className="size-1.5 rounded-full bg-emphasis" />
              Experimental Wayland desktop
            </p>
            <h1 className="max-w-[620px] font-display text-5xl font-semibold leading-[1.04] tracking-[-0.055em] sm:text-6xl lg:text-[4.5rem]">
              A desktop that moves with you.
            </h1>
            <p className="mt-6 max-w-xl text-base leading-7 text-muted sm:text-lg sm:leading-8">
              Ferron is an in-development Linux desktop built around scrollable
              tiling, a native shell, and tools that work together in one
              Wayland session.
            </p>

            <div className="mt-8 flex flex-wrap items-center gap-3">
              <Link
                to="/docs/introduction"
                className="inline-flex min-h-11 items-center gap-2 rounded-md bg-ink px-5 text-sm font-medium text-bg transition-opacity hover:opacity-85"
              >
                Explore documentation <span aria-hidden="true">→</span>
              </Link>
              <a
                href="https://github.com/jeganxthan/Ferron"
                target="_blank"
                rel="noreferrer"
                className="inline-flex min-h-11 items-center gap-2 rounded-md border border-line px-5 text-sm text-ink transition-colors hover:bg-panel"
              >
                View source <span aria-hidden="true">↗</span>
              </a>
            </div>

            <p className="mt-8 text-xs leading-6 text-faint">
              Built with Rust <span className="px-2 text-line">/</span> Powered
              by Smithay <span className="px-2 text-line">/</span> Still in
              development
            </p>
          </div>

          <figure className="relative min-w-0">
            <div
              aria-hidden="true"
              className="absolute -inset-8 -z-10 rounded-full bg-white/[0.035] blur-3xl"
            />
            <div className="overflow-hidden rounded-xl border border-white/10 bg-panel shadow-2xl shadow-black/40">
              <div className="flex h-10 items-center gap-2 border-b border-white/10 px-4">
                <span className="size-2 rounded-full bg-white/20" />
                <span className="size-2 rounded-full bg-white/20" />
                <span className="size-2 rounded-full bg-white/20" />
                <span className="ml-2 text-[10px] text-faint">Ferron desktop</span>
              </div>
              <img
                src={screenshot}
                alt="Ferron launcher open over the desktop wallpaper"
                className="block h-auto w-full"
                fetchPriority="high"
              />
            </div>
            <figcaption className="mt-3 text-right text-[11px] text-faint">
              Launcher preview · Ferron is actively in development
            </figcaption>
          </figure>
        </section>

        <section className="border-y border-line bg-white/[0.015]">
          <div className="mx-auto grid max-w-[1240px] divide-y divide-line px-5 sm:px-8 md:grid-cols-3 md:divide-x md:divide-y-0 lg:px-12">
            {features.map((feature) => (
              <article key={feature.number} className="py-7 md:px-7 md:first:pl-0 md:last:pr-0">
                <span className="font-mono text-[11px] text-faint">{feature.number}</span>
                <h2 className="mt-3 font-display text-lg font-medium tracking-tight">
                  {feature.title}
                </h2>
                <p className="mt-2 text-sm leading-6 text-muted">{feature.description}</p>
              </article>
            ))}
          </div>
        </section>
      </main>

      <footer className="mx-auto flex max-w-[1240px] flex-wrap items-center justify-between gap-3 px-5 py-6 text-xs text-faint sm:px-8 lg:px-12">
        <span>Ferron · An experimental Wayland desktop</span>
        <Link
          to="/docs/introduction"
          className="text-muted transition-colors hover:text-ink"
        >
          Read the documentation →
        </Link>
      </footer>
    </div>
  );
}
