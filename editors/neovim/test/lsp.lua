-- Checks the plugin against the real `uni lsp`, in Neovim with no user configuration:
--
--   nvim --headless -u NONE -l test/lsp.lua          (from editors/neovim)
--
-- The compiler is $UNI, else compiler/target/release/uni, else `uni` on PATH.
local here = vim.fn.fnamemodify(debug.getinfo(1, "S").source:sub(2), ":p:h:h")
local repo = vim.fn.fnamemodify(here, ":h:h")
local uni = vim.env.UNI
if not uni or uni == "" then
  uni = repo .. "/compiler/target/release/uni"
  if vim.fn.executable(uni) == 0 then
    uni = "uni"
  end
end
if vim.fn.executable(uni) == 0 then
  print("skipped: no uni; set UNI to the executable")
  os.exit(0)
end

vim.opt.runtimepath:prepend(here)
vim.cmd("filetype on")
vim.filetype.add({ extension = { uni = "uni" } })

local failures = 0
local function check(ok, what)
  io.stdout:write((ok and "ok      " or "FAILED  ") .. what .. "\n")
  if not ok then
    failures = failures + 1
  end
end

require("uni").setup({ treesitter = false, lsp = { cmd = { uni, "lsp" } }, run = { uni = uni } })
for _, name in ipairs({ "uni.run", "uni.debug", "uni.runTest", "uni.debugTest" }) do
  check(type(vim.lsp.commands[name]) == "function", "the lens command " .. name .. " has a handler")
end

local file = repo .. "/examples/19_tests.uni"
vim.cmd("edit " .. vim.fn.fnameescape(file))
local buf = vim.api.nvim_get_current_buf()
check(vim.bo[buf].filetype == "uni", "a .uni file is of file type uni")

local client
check(vim.wait(10000, function()
  client = vim.lsp.get_active_clients({ bufnr = buf, name = "uni" })[1]
  return client ~= nil and client.initialized
end, 50), "uni lsp starts and attaches")
if not client then
  os.exit(1)
end

local caps = client.server_capabilities
for _, cap in ipairs({ "codeLensProvider", "typeDefinitionProvider", "implementationProvider", "callHierarchyProvider", "documentHighlightProvider", "selectionRangeProvider", "documentRangeFormattingProvider" }) do
  check(caps[cap] ~= nil, "the server announces " .. cap)
end

-- The lenses arrive on their own after the server attaches.
local lenses = {}
check(vim.wait(10000, function()
  lenses = vim.lsp.codelens.get(buf)
  return #lenses > 0
end, 50), "code lenses are shown")
local names = {}
for _, lens in ipairs(lenses) do
  if lens.command then
    names[lens.command.command] = lens.command.arguments
  end
end
check(names["uni.runTest"] ~= nil and names["uni.debugTest"] ~= nil, "Run test and Debug test above the tests")

-- Run test opens a terminal running `uni test FILE --filter NAME`.
local args = names["uni.runTest"]
if args then
  vim.lsp.commands["uni.runTest"]({ command = "uni.runTest", arguments = args })
  local term = vim.api.nvim_get_current_buf()
  local job = vim.b[term].terminal_job_id
  check(job ~= nil, "Run test opens a terminal")
  local text = ""
  vim.wait(20000, function()
    text = table.concat(vim.api.nvim_buf_get_lines(term, 0, -1, false), "\n")
    return text:find("passed") ~= nil
  end, 100)
  check(text:find("1 passed") ~= nil and text:find(args[2], 1, true) ~= nil, "the test runs alone: " .. text:gsub("%s+$", ""):gsub("\n", " | "))
end

-- A file with constructors, implicit members, and modes in fn types and closures: the
-- server reads it, and lists the constructors as functions of their types.
local function symbols_of(path)
  vim.cmd("edit " .. vim.fn.fnameescape(path))
  local b = vim.api.nvim_get_current_buf()
  vim.wait(10000, function()
    return vim.lsp.get_active_clients({ bufnr = b, name = "uni" })[1] ~= nil
  end, 50)
  local result = vim.lsp.buf_request_sync(b, "textDocument/documentSymbol", { textDocument = vim.lsp.util.make_text_document_params(b) }, 10000)
  local found = {}
  local function walk(list, parent)
    for _, symbol in ipairs(list or {}) do
      found[(parent and parent .. "." or "") .. symbol.name] = true
      walk(symbol.children, symbol.name)
    end
  end
  for _, response in pairs(result or {}) do
    walk(response.result)
  end
  return found
end
local constructors = symbols_of(repo .. "/compiler/tests/conformance/09_constructors.uni")
check(constructors["Duration.Seconds"] and constructors["Duration.Millis"] and constructors["Level.Parse"], "constructors are symbols of their types")
local modes = symbols_of(repo .. "/compiler/tests/conformance/08_fn_modes.uni")
check(modes["update"] ~= nil, "a file with modes in fn types and closures has its symbols")

client.stop()
print(failures == 0 and "all passed" or (failures .. " failed"))
os.exit(failures == 0 and 0 or 1)
