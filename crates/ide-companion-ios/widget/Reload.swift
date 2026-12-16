// WidgetKit offers its reload to Swift only, so the Rust app calls it through this C symbol.
import WidgetKit

@_cdecl("dango_reload_widgets")
public func dangoReloadWidgets() {
    WidgetCenter.shared.reloadAllTimelines()
}
