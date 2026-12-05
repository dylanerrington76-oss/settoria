// The home page (`/`): the title and a stack of big buttons that lead to the game, the map editor, the changelog, more
// maps and the source. "Play" goes to the start page of the game (create or join a room); it and the two other pages of
// the app are links handled in the app (like the footer's), so the socket stays as it is, and a click with a modifier key
// still opens them in a new tab. The two outside links open in a new tab.
import type { ReactNode } from 'react';
import { AUTHOR_NAME, DROPBOX_URL, GITHUB_URL, ThemeButton } from './Footer';
import { linkClick } from './route';

function Icon({ children }: { children: ReactNode }) {
  return (
    <span className="home-icon" aria-hidden="true">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
        <circle cx="12" cy="12" r="10.2" />
        {children}
      </svg>
    </span>
  );
}

const PlayIcon = () => (
  <Icon>
    <path d="M10 8.2v7.6l6-3.8z" fill="currentColor" />
  </Icon>
);
// a hex tile, the shape the maps are made of
const MapEditorIcon = () => (
  <Icon>
    <path d="M12 6.6 16.7 9.3v5.4L12 17.4 7.3 14.7V9.3z" />
  </Icon>
);
// the changelog page's own background picture, cropped to the circle
const ChangelogIcon = () => <span className="home-icon home-icon-photo" aria-hidden="true" />;
// a globe
const MoreMapsIcon = () => (
  <Icon>
    <path d="M2.2 12h19.6" />
    <path d="M12 2.2c2.7 2.8 4 6.1 4 9.8s-1.3 7-4 9.8c-2.7-2.8-4-6.1-4-9.8s1.3-7 4-9.8z" />
  </Icon>
);
// the GitHub mark is a circle already, so it fills the badge
const GithubIcon = () => (
  <span className="home-icon home-icon-fill" aria-hidden="true">
    <svg viewBox="0 0 16 16" fill="currentColor">
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
    </svg>
  </span>
);

export default function Home({ onPlay, onMapEditor, onChangelog }: { onPlay: () => void; onMapEditor: () => void; onChangelog: () => void }) {
  return (
    <div className="entry">
      <main className="centered">
        <div className="panel home">
          <header className="home-head">
            <h1>Settoria</h1>
            <p className="home-by">Created by {AUTHOR_NAME}</p>
          </header>
          <nav className="home-menu" aria-label="Settoria">
            <a className="home-btn" href="/play" onClick={linkClick(onPlay)}>
              <PlayIcon />
              Play
            </a>
            <a className="home-btn" href="/map-editor" onClick={linkClick(onMapEditor)}>
              <MapEditorIcon />
              Map Editor
            </a>
            <a className="home-btn" href="/changelog" onClick={linkClick(onChangelog)}>
              <ChangelogIcon />
              Changelog
            </a>
            <a className="home-btn" href={DROPBOX_URL} target="_blank" rel="noopener noreferrer" aria-label="More Maps (opens in a new tab)">
              <MoreMapsIcon />
              More Maps
            </a>
            <a className="home-btn" href={GITHUB_URL} target="_blank" rel="noopener noreferrer" aria-label="Github (opens in a new tab)">
              <GithubIcon />
              Github
            </a>
          </nav>
        </div>
      </main>
      <footer className="site-footer">
        <ThemeButton />
      </footer>
    </div>
  );
}