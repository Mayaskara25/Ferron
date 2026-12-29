import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from gi.repository import GLib

spec = importlib.util.spec_from_file_location("portal", Path(__file__).with_name("ferron-portal.py"))
portal = importlib.util.module_from_spec(spec)
spec.loader.exec_module(portal)


def request(method="OpenFile", **options):
    args = GLib.Variant("(osssa{sv})", ("/test", "app", "", "Open Folder", options))
    return portal.Dialog(Mock(), method, args, Mock())


class PortalTests(unittest.TestCase):
    def test_uri_encoding_and_count(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp, "space # %")
            folder.mkdir()
            path = bytes(folder) + b"\0"
            self.assertEqual(portal.selected_paths(path, False), [folder.as_uri()])
            self.assertEqual(portal.selected_paths(path * 2, False), [])
            self.assertEqual(portal.selected_paths(path * 2, True), [folder.as_uri()] * 2)
            for invalid in [b"", path[:-1], b".\0", b"/etc/passwd\0", b"/not-a-folder-here\0"]:
                self.assertEqual(portal.selected_paths(invalid, True), [])

    def test_open_and_save_destinations(self):
        with tempfile.TemporaryDirectory() as tmp:
            file = Path(tmp, "sample file.txt")
            data = bytes(file) + b"\0"
            self.assertEqual(portal.selected_paths(data, False, "open"), [])
            self.assertEqual(portal.selected_paths(data, False, "save"), [file.as_uri()])
            file.touch()
            self.assertEqual(portal.selected_paths(data, False, "open"), [file.as_uri()])
            self.assertEqual(portal.selected_paths(data * 2, True, "save"), [])
            self.assertEqual(portal.selected_paths(bytes(Path(tmp)) + b"\0", False, "save"), [])
            link = Path(tmp, "link")
            link.symlink_to(file)
            self.assertEqual(portal.selected_paths(bytes(link) + b"\0", False, "save"), [])

    def test_browser_document_filters(self):
        docs = ("Documents", [(0, "*.[Dd][Oo][Cc]"), (0, "*.[dD][oO][cC][xX]")])
        self.assertIn("*.pdf", portal.filter_patterns({"filters": [("PDF", [(1, "application/pdf")])]}).split(";"))
        pdf = ("PDF", [(0, "*.[pP][Dd][fF]")])
        self.assertEqual(portal.filter_patterns({"filters": [docs, pdf]}), "*.doc;*.docx;*.pdf")
        self.assertEqual(portal.filter_patterns({"filters": [docs, pdf], "current_filter": pdf}), "*.pdf")
        self.assertEqual(portal.filter_patterns({"filters": [("Other", [(0, "*.[ab]")])]}), "")

    def test_pdf_upload_through_portal(self):
        with tempfile.TemporaryDirectory() as tmp:
            pdf = Path(tmp, "Resume.PDF")
            pdf.touch()
            helper = Path(tmp, "picker")
            helper.write_text("""#!/usr/bin/python3
import os, sys
assert os.environ["FERRON_MODE"] == "open"
assert os.environ["FERRON_PATTERNS"] == "*.pdf"
os.write(0, os.fsencode(os.path.join(sys.argv[2], "Resume.PDF")) + bytes(1))
""")
            helper.chmod(0o700)
            filters = [("PDF", [(0, "*.[pP][dD][fF]")])]
            dialog = request(filters=GLib.Variant("a(sa(us))", filters),
                             current_folder=GLib.Variant("ay", tmp.encode() + b"\0"))
            invocation = dialog.invocation
            with patch.object(portal, "PICKER", helper), patch.object(
                    GLib, "idle_add", side_effect=lambda func, *args: func(*args)):
                dialog.pick()
            status, results = invocation.return_value.call_args.args[0].unpack()
            self.assertEqual(status, 0)
            self.assertEqual(results["uris"], [pdf.as_uri()])

    def test_browser_filter_and_native_routing(self):
        filters = [("Images", [(0, "*.png"), (0, "*.jpg")]), ("All", [(0, "*")])]
        self.assertEqual(portal.filter_patterns({"filters": filters}), "*.png;*.jpg")
        self.assertEqual(portal.filter_patterns({"current_filter": filters[1]}), "")
        for method in ["OpenFile", "SaveFile"]:
            dialog = request(method, filters=GLib.Variant("a(sa(us))", filters))
            with patch("threading.Thread") as thread:
                dialog.start()
                thread.return_value.start.assert_called_once()
            dialog.bus.call.assert_not_called()

    def test_delegate_extra_choices_unchanged(self):
        for method in ["OpenFile", "SaveFile", "SaveFiles"]:
            dialog = request(method, choices=GLib.Variant("a(ssa(ss)s)", [("add", "Add", [], "false")]))
            dialog.start()
            self.assertEqual(dialog.bus.call.call_args.args[:5],
                             (portal.GTK, portal.OBJECT, portal.CHOOSER, method, dialog.args))
            response = GLib.Variant("(ua{sv})", (0, {"uris": GLib.Variant("as", ["file:///test"])}))
            dialog.bus.call_finish.return_value = response
            invocation = dialog.invocation
            dialog.forward_done(dialog.bus, Mock())
            invocation.return_value.assert_called_once_with(response)

    def test_folder_picker_result(self):
        with tempfile.TemporaryDirectory() as tmp:
            helper = Path(tmp, "picker")
            helper.write_text("#!/usr/bin/python3\nimport os, sys\nos.write(0, os.fsencode(sys.argv[2]) + bytes(1))\n")
            helper.chmod(0o700)
            dialog = request(directory=GLib.Variant("b", True),
                             filters=GLib.Variant("a(sa(us))", [("All", [(0, "*")])]),
                             current_folder=GLib.Variant("ay", tmp.encode() + b"\0"))
            invocation = dialog.invocation
            with patch.object(portal, "PICKER", helper), patch.object(
                    GLib, "idle_add", side_effect=lambda func, *args: func(*args)):
                with patch("threading.Thread") as thread:
                    dialog.start()
                    thread.return_value.start.assert_called_once()
                dialog.pick()
            status, results = invocation.return_value.call_args.args[0].unpack()
            self.assertEqual(status, 0)
            self.assertEqual(results["uris"], [Path(tmp).as_uri()])

    def test_close_terminates_only_its_request(self):
        dialog = request(directory=GLib.Variant("b", True))
        invocation = dialog.invocation
        dialog.child = Mock()
        dialog.child.poll.return_value = None
        dialog.close(dialog.bus, invocation.get_sender(), "/test", portal.REQUEST, "Close", None, Mock())
        dialog.child.terminate.assert_called_once()
        self.assertEqual(invocation.return_value.call_args.args[0].unpack(), (1, {}))
        dialog.finish(0, {})
        invocation.return_value.assert_called_once()


if __name__ == "__main__":
    unittest.main()
