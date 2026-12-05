// Small footer for the pre-game screens
import { linkClick } from './route';
import { THEME_PREFS, useThemePref } from './theme';

export const AUTHOR_NAME = 'Dylan Errington';
export const GITHUB_URL = 'https://github.com/dylanerrington76-oss/settoria';
export const DROPBOX_URL = 'https://www.dropbox.com/scl/fo/ocif8131i5kwiltcsrwt6/APjsNsMQU3npu6gxSD8yGoQ?rlkey=5keoen992lrb4hkz54ey18tae&st=do0b6zdx&dl=0';
const CONTACT_EMAIL = 'dylan.errington23@icloud.com';

/** "theme: auto" and so on: a button that looks like the footer's links and steps through Auto, Light and Dark. */
export function ThemeButton() {
  const [theme, setTheme] = useThemePref();
  const next = THEME_PREFS[(THEME_PREFS.findIndex((t) => t.id === theme) + 1) % THEME_PREFS.length];
  return (
    <button type="button" className="footer-link" onClick={() => setTheme(next.id)} title={`Appearance: ${theme}. Click for ${next.label.toLowerCase()}`}>
      theme: {theme}
    </button>
  );
}

export default function Footer({ onHome, onChangelog, onMapEditor }: { onHome: () => void; onChangelog: () => void; onMapEditor: () => void }) {
  return (
    <footer className="site-footer">
      <span>Created by {AUTHOR_NAME}</span>
      <a href="/" onClick={linkClick(onHome)}>
        home
      </a>
      <a href={GITHUB_URL} target="_blank" rel="noopener noreferrer">
        github
      </a>
      <a href="/changelog" onClick={linkClick(onChangelog)}>
        changelog
      </a>
      <a href="/map-editor" onClick={linkClick(onMapEditor)}>
        map editor
      </a>
      <a href={DROPBOX_URL} target="_blank" rel="noopener noreferrer">
        more maps
      </a>
      <a href={`mailto:${CONTACT_EMAIL}`}>contact</a>
      <ThemeButton />
    </footer>
  );
}
