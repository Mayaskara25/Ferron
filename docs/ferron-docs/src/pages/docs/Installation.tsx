import DocPage from "../../components/docs/DocPage";
import { CodeBlock, Note, Section } from "../../components/docs/Content";

const sections = [
  { id: "get-the-source", title: "Get the source" },
  { id: "check-the-build", title: "Check the build" },
  { id: "install-session", title: "Install the session" },
  { id: "sudo-authentication", title: "Sudo and authentication" },
];

export default function Installation() {
  return (
    <DocPage
      eyebrow="Getting started"
      title="Install Ferron Desktop"
      description="Add a Wayland session to your existing Linux system. This guide uses SDDM. Check the build and review system changes before installing."
      sections={sections}
    >
      <Section id="get-the-source" index="01" title="Get the source">
        <p>
          Clone the Ferron repository and enter its root directory. The source
          includes the compositor and the desktop components.
        </p>
        <CodeBlock label="Terminal">{`git clone https://github.com/jeganxthan/Ferron.git
cd Ferron`}</CodeBlock>
      </Section>

      <Section id="check-the-build" index="02" title="Check the build">
        <p>
          The repository's SDDM installer has a build-only mode. It compiles
          the components and validates the session without installing files or
          changing system services.
        </p>
        <CodeBlock label="Terminal">{`./crates/compositor/install-sddm.sh --build-only`}</CodeBlock>
        <Note>
          There is no root-level <code>install.sh</code> in this checkout. The
          installer provided by the project is{" "}
          <code>crates/compositor/install-sddm.sh</code>; run it from the
          repository root.
        </Note>
      </Section>

      <Section id="install-session" index="03" title="Install the SDDM session">
        <p>
          After reviewing the script and its effects, run it as your regular
          desktop user. It builds the release applications, installs Ferron
          binaries and user services, registers the session with SDDM, and
          installs/enables the system memory-pressure service. It requests
          administrator access for system files.
        </p>
        <CodeBlock label="Terminal">{`./crates/compositor/install-sddm.sh`}</CodeBlock>
        <p>
          To stage files for inspection instead of installing them into the
          live system, set <code>DESTDIR</code> to a new absolute directory
          other than <code>/</code>:
        </p>
        <CodeBlock label="Terminal">{`DESTDIR=/tmp/ferron-stage ./crates/compositor/install-sddm.sh`}</CodeBlock>
        <Note>
          Save your work and reboot after installation before selecting Ferron
          in SDDM. This project is not complete; use a test machine or a
          separate user account and keep a way to return to your existing
          desktop session.
        </Note>
      </Section>

      <Section id="sudo-authentication" index="04" title="Sudo and authentication">
        <p>
          Run the installer from a terminal as your normal user. When it needs
          system privileges, sudo requests authentication. On systems with
          Ferron's fingerprint integration configured, a graphical fingerprint
          prompt can appear while the terminal command waits. Password
          authentication remains available through the original terminal
          prompt.
        </p>
        <p>
          The graphical prompt is an authentication companion; it does not
          silently approve commands or replace the terminal's sudo session.
          Fingerprint support depends on the system's PAM configuration and
          fingerprint reader setup.
        </p>
      </Section>
    </DocPage>
  );
}
