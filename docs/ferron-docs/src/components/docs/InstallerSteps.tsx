const steps = [
  ["Welcome", "Boot Ferron OS and choose Install Ferron OS to start the preview. No virtual disk is required."],
  ["Keyboard layout", "Compare US, UK, Dvorak and Colemak. Your active keyboard layout still controls password input."],
  ["Wi-Fi", "Choose Continue to scan and connect. In a VM, pass through a USB Wi-Fi adapter to test wireless setup."],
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
