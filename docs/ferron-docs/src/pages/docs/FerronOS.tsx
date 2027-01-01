import { Link } from "react-router-dom";
import InstallerSteps from "../../components/docs/InstallerSteps";
import DocPage from "../../components/docs/DocPage";
import { CodeBlock, Note, ScreenshotFigure, Section } from "../../components/docs/Content";

const sections = [
  { id: "preview", title: "Live preview" },
  { id: "build", title: "Build the ISO" },
  { id: "boot", title: "Boot in virt-manager" },
  { id: "setup", title: "Explore setup" },
];

export default function FerronOS() {
  return (
    <DocPage
      eyebrow="Arch Linux · x86_64"
      title="Ferron OS"
      description="Ferron OS pairs Ferron Desktop with an Arch Linux base. The live image gives you a first look at the graphical installer, from boot to final review."
      sections={sections}
    >
      <Section id="preview" index="01" title="Live preview">
        <ScreenshotFigure
          src="os.png"
          alt="White Ferron OS welcome card over a blurred view of Vernazza at sunset"
          caption="The installer opens in a dedicated fullscreen session."
        />
        <Note>
          The preview ends with a review of your choices. It leaves disks and system accounts unchanged.
          To use Ferron on your current distribution, follow the{" "}
          <Link className="text-ink underline underline-offset-4" to="/docs/installation">desktop guide</Link>.
        </Note>
        <p>
          The OS project lets us develop boot graphics, hardware services and the
          installer together. We plan to carry your setup choices into the first
          desktop session. Today, you can preview the interface from the repository
          root without building an ISO.
        </p>
        <CodeBlock label="Windowed preview">{`rtk cargo run --locked --manifest-path os/ferron-installer/Cargo.toml`}</CodeBlock>
      </Section>
      <Section id="build" index="02" title="Build the ISO">
        <p>
          Use an x86_64 Arch or Fedora build machine. Check the{" "}
          <a className="text-ink underline underline-offset-4" href="https://github.com/jeganxthan/Ferron/tree/main/os/ferron-installer#readme">build dependencies</a>{" "}
          first. Fedora packaging runs a privileged Podman container with host
          device access. Use a trusted machine, container image and ISO profile.
        </p>
        <CodeBlock label="Run as a regular user">{`git clone https://github.com/jeganxthan/Ferron.git
cd Ferron
./scripts/build-welcome-iso.sh`}</CodeBlock>
        <p>Find the image in <code>~/Ferron-ISO/</code> or set <code>FERRON_ISO_OUT</code> before building.</p>
      </Section>
      <Section id="boot" index="03" title="Boot in virt-manager">
        <ol className="list-decimal space-y-3 pl-5 marker:text-emphasis">
          <li>Create a virtual machine using the ISO as local installation media. Give it 2 CPUs and 4 GiB of RAM. Attach a blank virtual disk to preview a layout.</li>
          <li>Choose UEFI with Secure Boot disabled for GRUB, or BIOS for Syslinux.</li>
          <li>Enable Virtio 3D acceleration and Spice OpenGL to run Ferron on a supported host. Software-only VMs use Cage as a fallback.</li>
          <li>Boot from the ISO and select <strong>Ferron OS</strong>.</li>
        </ol>
      </Section>
      <Section id="setup" index="04" title="Explore setup">
        <InstallerSteps />
        <p>You can continue to account setup without a virtual disk. Use a test password of at least eight characters. A successful check clears both password fields. Choose <strong>Edit</strong> on the review page to revisit any step.</p>
        <p>Custom partitioning previews a whole-drive replacement. Enter whole GiB for home and swap, or leave either blank to omit it. Root takes the remaining space after boot and GPT overhead. Choose <strong>Current partitions</strong> to discard the proposed changes.</p>
        <p>The default VM network adapter provides Ethernet. Power off the VM when you finish exploring the preview.</p>
        <p>If the screen stays black, send Ctrl+Alt+F2 from virt-manager and inspect the session log.</p>
        <CodeBlock label="Live console">{`journalctl -b -u ferron-welcome.service`}</CodeBlock>
      </Section>
    </DocPage>
  );
}
