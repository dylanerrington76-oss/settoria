// The home page (`/`): the title and a stack of big buttons that lead to the game, the map editor, replays, the changelog,
// more maps and the source. "Play" goes to the start page of the game (create or join a room); it and the three other pages of
// the app are links handled in the app (like the footer's), so the socket stays as it is, and a click with a modifier key
// still opens them in a new tab. The two outside links open in a new tab.
import { AUTHOR_NAME, DROPBOX_URL, GITHUB_URL, ThemeButton } from './Footer';
import { linkClick } from './route';

const PlayIcon = () => <span className="home-icon play-icon-photo" aria-hidden="true" />;

const MapEditorIcon = () => <span className="home-icon map-editor-photo" aria-hidden="true" />;

// a film strip's play button
const ReplayIcon = () => (
  <span className="home-icon home-icon-fill" aria-hidden="true">
    <svg viewBox="0 0 16 16" fill="currentColor">
      <path d="M8 0a8 8 0 1 0 0 16A8 8 0 0 0 8 0zm0 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13zM6 4.6v6.8L11.5 8 6 4.6z" />
    </svg>
  </span>
);

const ChangelogIcon = () => <span className="home-icon home-icon-photo" aria-hidden="true" />;
// a globe
const MoreMapsIcon = () => <span className="home-icon more-maps-photo" aria-hidden="true" />;

const GithubIcon = () => (
  <span className="home-icon home-icon-fill" aria-hidden="true">
    <svg viewBox="0 0 16 16" fill="currentColor">
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
    </svg>
  </span>
);

export default function Home({ onPlay, onMapEditor, onReplay, onChangelog }: { onPlay: () => void; onMapEditor: () => void; onReplay: () => void; onChangelog: () => void }) {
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
            <a className="home-btn" href="/replay" onClick={linkClick(onReplay)}>
              <ReplayIcon />
              Replay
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