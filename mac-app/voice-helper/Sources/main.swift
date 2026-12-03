// voice-helper: started by SMS Bridge.app. Reads commands from stdin, writes events to stdout.
// Quits when stdin closes, so it never outlives the app.

import Foundation

setvbuf(stdout, nil, _IOLBF, 0)

let output = DispatchQueue(label: "voice-helper.output")
func send(_ line: String) {
    output.async { print(line) }
}

let controller = HandsFreeController(emit: send)

Thread.detachNewThread {
    while let line = readLine(strippingNewline: true) {
        if line.isEmpty { continue }
        let parsed = parseCommand(line)
        DispatchQueue.main.async {
            switch parsed {
            case .success(.quit): exit(0)
            case .success(let command): controller.handle(command)
            case .failure(let error): send(errorEvent("Bad command: \(error)"))
            }
        }
    }
    DispatchQueue.main.async { exit(0) }
}

controller.publish(force: true)
RunLoop.main.run()
