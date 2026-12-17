// What scripts/ui-test.mjs bundles: the pieces of the UI it renders and checks.
export { Lobby, GameScreen } from '../src/App';
export { default as Board } from '../src/Board';
export { InfoDialog, Log } from '../src/ui';
export { settingsDifferences } from '../src/GameSettings';
export { mostPoints, parseSettingsFile, randomSettings } from '../src/settingsFile';
export { fixture, SETTING_SPECS, STANDARD } from '../src/mock/fixtures';
export { standardSettings } from '../src/types';
export { seenBoard } from '../src/mist';
export { setTerrainSpecs, terrainSpecs } from '../src/terrainSpecs';
