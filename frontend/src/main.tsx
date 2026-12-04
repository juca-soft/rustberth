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
import { ProjectDeployments, ProjectLogs, ProjectSettings } from "./pages/ProjectTabs";
import { System } from "./pages/System";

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
          { path: "logs", element: <ProjectLogs /> },
          { path: "settings", element: <ProjectSettings /> },
        ],
      },
      { path: "deployments", element: <Deployments /> },
      { path: "deployments/:id", element: <DeploymentPage /> },
      { path: "settings", element: <System /> },
      { path: "*", element: <Navigate to="/projects" replace /> },
    ],
  },
]);

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
