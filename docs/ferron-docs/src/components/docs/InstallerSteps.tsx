const steps = [
  ["Welcome", "Boot Ferron OS and choose Install Ferron OS to start the preview. Attach a blank virtual disk to try layout options."],
  ["Keyboard layout", "Compare US, UK, Dvorak and Colemak. Your active keyboard layout still controls password input."],
  ["Wi-Fi", "Choose Continue to scan and connect. In a VM, pass through a USB Wi-Fi adapter to test wireless setup."],
  ["Disk configuration", "Continue even when offline. Review existing partitions or preview a whole-drive ext4 or Btrfs layout on an unused disk."],
  ["Create account", "Edit the suggested username and confirm a test password. Continue to validate the form locally."],
  ["Appearance", "Compare light and dark desktop previews."],
  ["Time zone", "Find your city or region in the searchable time zone list."],
  ["Profile · Optional", "Choose a display name and color for your initials avatar, or skip this step."],
  ["Mail · Optional", "Preview an email address and optional server names. No provider sign-in is needed."],
  ["Review", "Check the partition plan and personal settings. Edit a step to change your choices."],
];

export default function InstallerSteps() {
  return (
    <ol className="grid gap-5 [grid-template-columns:repeat(auto-fit,minmax(min(100%,12rem),1fr))]">
      {steps.map(([name, text], index) => (
        <li key={name} className="border-t border-line pt-5">
          <h3 className="flex items-center gap-3 text-base font-semibold text-ink">
            <span className="font-mono text-xs font-medium text-emphasis">0{index + 1}</span>
            {name}
          </h3>
          <p className="mt-2 text-sm leading-6 text-muted">{text}</p>
        </li>
      ))}
    </ol>
  );
}
