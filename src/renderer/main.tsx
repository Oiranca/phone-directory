import React from "react";
import ReactDOM from "react-dom/client";
import { RouterProvider } from "react-router/dom";
import { isTauri } from "@tauri-apps/api/core";
import { router } from "./app/router";
import { ToastProvider } from "./components/feedback/ToastRegion";
import { createTauriHospitalDirectoryApi } from "./services/tauri-api";
import "./styles/globals.css";

if (isTauri()) {
  window.hospitalDirectory = createTauriHospitalDirectoryApi();
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ToastProvider>
      <RouterProvider router={router} />
    </ToastProvider>
  </React.StrictMode>
);
