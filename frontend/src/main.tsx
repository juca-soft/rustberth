import { MotionConfig } from "motion/react";
import { Tooltip } from "radix-ui";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, Navigate, RouterProvider } from "react-router";
import { Toaster } from "sonner";
import "./index.css";
import { Shell } from "./components/Shell";
import { applyTheme, initialTheme, useTheme } from "./lib/hooks";
import { Configure } from "./pages/Configure";
import { DeploymentPage, Deployments } from "./pages/Deployments";
import { Login } from "./pages/Login";
import { NewProject } from "./pages/NewProject";
import { Overview } from "./pages/Overview";
import { ProjectLayout, ProjectOverview } from "./pages/Project";
import { Projects } from "./pages/Projects";
import { ProjectDomains } from "./pages/ProjectDomains";
import { ProjectPreviews } from "./pages/ProjectPreviews";
import { ProjectDeployments, ProjectLogs, ProjectSettings } from "./pages/ProjectTabs";
import { AccountSettings, CloudflareSettings, GeneralSettings, ServerInfo, SettingsLayout, ToolSettings } from "./pages/Settings";
import { GithubSettings } from "./pages/SettingsGithub";
import { UpdateSettings } from "./pages/SettingsUpdates";
import { Setup } from "./pages/Setup";

applyTheme(initialTheme());

const router = createBrowserRouter([
  { path: "/login", element: <Login /> },
  { path: "/setup", element: <Setup /> },
  {
    path: "/",
    element: <Shell />,
    children: [
      { index: true, element: <Overview /> },
      { path: "projects", element: <Projects /> },
      { path: "new", element: <NewProject /> },
      { path: "new/configure", element: <Configure /> },
      {
        path: "projects/:id",
        element: <ProjectLayout />,
        children: [
          { index: true, element: <ProjectOverview /> },
          { path: "deployments", element: <ProjectDeployments /> },
          { path: "previews", element: <ProjectPreviews /> },
          { path: "domains", element: <ProjectDomains /> },
          { path: "logs", element: <ProjectLogs /> },
          { path: "settings", element: <ProjectSettings /> },
        ],
      },
      { path: "deployments", element: <Deployments /> },
      { path: "deployments/:id", element: <DeploymentPage /> },
      {
        path: "settings",
        element: <SettingsLayout />,
        children: [
          { index: true, element: <GeneralSettings /> },
          { path: "github", element: <GithubSettings /> },
          { path: "cloudflare", element: <CloudflareSettings /> },
          { path: "updates", element: <UpdateSettings /> },
          { path: "tools", element: <ToolSettings /> },
          { path: "server", element: <ServerInfo /> },
          { path: "account", element: <AccountSettings /> },
        ],
      },
      { path: "*", element: <Navigate to="/" replace /> },
    ],
  },
]);

function App() {
  const [theme] = useTheme();
  return (
    <MotionConfig reducedMotion="user">
      <Tooltip.Provider delayDuration={300}>
        <RouterProvider router={router} />
      </Tooltip.Provider>
      <Toaster theme={theme} position="bottom-right" richColors closeButton toastOptions={{ style: { fontFamily: "inherit", borderRadius: 14 } }} />
    </MotionConfig>
  );
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
