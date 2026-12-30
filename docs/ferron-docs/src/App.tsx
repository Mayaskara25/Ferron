import { useEffect } from "react";
import { BrowserRouter, Navigate, Route, Routes, useLocation } from "react-router-dom";

import DocsLayout from "./components/docs/DocsLayout";
import Architecture from "./pages/docs/Architecture";
import Introduction from "./pages/docs/Introduction";
import Installation from "./pages/docs/Installation";
import FerronOS from "./pages/docs/FerronOS";
import Home from "./pages/Home";

function ScrollToTop() {
  const { pathname, hash } = useLocation();

  useEffect(() => {
    if (!hash) window.scrollTo(0, 0);
  }, [pathname, hash]);

  return null;
}

export default function App() {
  const basename = import.meta.env.BASE_URL.replace(/\/$/, "");

  return (
    <BrowserRouter basename={basename}>
      <ScrollToTop />
      <Routes>
        <Route path="/" element={<Home />} />

        <Route path="/docs" element={<DocsLayout />}>
          <Route index element={<Navigate to="introduction" replace />} />
          <Route path="introduction" element={<Introduction />} />
          <Route path="installation" element={<Installation />} />
          <Route path="ferron-os" element={<FerronOS />} />
          <Route path="architecture" element={<Architecture />} />
          <Route path="*" element={<Navigate to="/docs/introduction" replace />} />
        </Route>

        <Route path="*" element={<Navigate to="/docs/introduction" replace />} />
      </Routes>
    </BrowserRouter>
  );
}
