protocol NavigationScreenEvents: AnyObject {
    func viewWillAppear(_ animated: Bool)
    func viewDidAppear(_ animated: Bool)
    func viewWillDisappear(_ animated: Bool)
    func viewDidDisappear(_ animated: Bool)
}

struct NavigationScreenChange<Screen: NavigationScreenEvents> {
    let previous: Screen
    let next: Screen
    let transition: NavigationTransition

    func showAgain() -> Bool {
        guard previous === next else { return false }
        previous.viewWillDisappear(false)
        previous.viewDidDisappear(false)
        next.viewWillAppear(false)
        next.viewDidAppear(false)
        return true
    }

    func leave(takeOut: () -> Void, removeFromStack: () -> Void) {
        previous.viewWillDisappear(transition.animated)
        if !transition.animated { takeOut() }
        if transition.removesPrevious { removeFromStack() }
        if transition.animated { next.viewWillAppear(true) }
    }

    func finish(_ departure: @autoclosure () -> NavigationDeparture, release: () -> Void, detach: () -> Void) {
        if !transition.animated { next.viewWillAppear(false) }
        switch departure() {
        case .release: release()
        case .detach: detach()
        case .stay: return
        }
        previous.viewDidDisappear(transition.animated)
    }
}
