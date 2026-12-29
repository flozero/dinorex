rex.plugin{ name = "lab", module = "lab" }
rex.action{ name = "ask", title = "Ask", run = function(ctx) return { text = rex.ui.input{ title = "Branch", value = "main" }, pick = rex.ui.pick{ title = "Fruit", items = { "Apple", { id = "b", title = "Banana", icon = "star" } } } } end }
rex.bind("ctrl+y", function(ctx, ev) return true end)
rex.bind("ctrl+shift+d", "pane.split", { direction = "right" })
rex.mode("resize")
rex.bind("resize/left", "pane.resize", { direction = "left" })
rex.bind("ctrl+b>c", "tab.new")
rex.set("open.handlers.text/csv", "com.superlogical.viewer.file")
