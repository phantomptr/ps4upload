// Part of the page itself, not a file to load: that load can fail in a Mac's web view, which then
// shows a question mark where the logo belongs. A copy of public/logo-square.png, the tab's icon.
import logo from "../assets/logo.png?inline";

/** The app's logo. Decorative wherever it sits beside the name, so hidden from assistive tech. */
export function AppLogo({ className = "" }: { className?: string }) {
  return <img src={logo} alt="" className={className} />;
}
