import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import { applyTheme, readTheme } from './settings'
import { AppRoute } from './Root.tsx'

applyTheme(readTheme())

createRoot(document.getElementById('root')!).render(
  <StrictMode><AppRoute /></StrictMode>,
)
