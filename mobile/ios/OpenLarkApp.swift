import SwiftUI

@main
struct OpenLarkApp: App {
    var body: some Scene {
        WindowGroup {
            OpenLarkContainer()
                .ignoresSafeArea()
        }
    }
}

private struct OpenLarkContainer: UIViewRepresentable {
    func makeUIView(context: Context) -> OpenLarkMetalView {
        OpenLarkMetalView(frame: .zero)
    }

    func updateUIView(_ view: OpenLarkMetalView, context: Context) {
        view.setNeedsLayout()
    }

    static func dismantleUIView(_ view: OpenLarkMetalView, coordinator: ()) {
        view.teardown()
    }
}
