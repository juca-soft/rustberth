import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { createBrowserRouter, Navigate, RouterProvider } from "react-router";
import "./index.css";
import { Shell } from "./components/Shell";
import { applyTheme, initialTheme } from "./lib/hooks";
import { Configure } from "./pages/Configure";
import { DeploymentPage, Deployments } from "./pages/Deployments";
import { Login } from "./pages/Login";
import { NewProject } from "./pages/NewProject";
import { ProjectLayout, ProjectOverview } from "./pages/Project";
import { Projects } from "./pages/Projects";
import { ProjectDomains } from "./pages/ProjectDomains";
import { ProjectPreviews } from "./pages/ProjectPreviews";
import { ProjectDeployments, ProjectLogs, ProjectSettings } from "./pages/ProjectTabs";
import { AccountSettings, GeneralSettings, ServerInfo, SettingsLayout, ToolSettings } from "./pages/Settings";
import { GithubSettings } from "./pages/SettingsGithub";

applyTheme(initialTheme());

const router = createBrowserRouter([
  { path: "/login", element: <Login /> },
  {
    path: "/",
    element: <Shell />,
    children: [
      { index: true, element: <Navigate to="/projects" replace /> },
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
          { path: "tools", element: <ToolSettings /> },
          { path: "server", element: <ServerInfo /> },
          { path: "account", element: <AccountSettings /> },
        ],
      },
      { path: "*", element: <Navigate to="/projects" replace /> },
    ],
  },
]);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
