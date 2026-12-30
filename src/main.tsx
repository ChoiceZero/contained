import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { ErrorBoundary } from './Crash';
import { setLanguage } from './lib/i18n';
import './styles.css';

setLanguage(null);
createRoot(document.getElementById('root')!).render(
  <ErrorBoundary>
    <App />
  </ErrorBoundary>,
);
