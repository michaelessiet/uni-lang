-- Uni support for Neovim: the tree-sitter parser and the language server.
--
--   require("uni").setup()
--
-- See README.md for the options.

local M = {}

M.defaults = {
  -- The language server. Set `lsp = false` to leave it alone.
  lsp = {
    cmd = { "uni", "lsp" },
    root_markers = { "uni.toml", ".git" },
    -- Show the server's code lenses (Run and Debug above `fn main`, Run test and Debug test
    -- above each test), refreshed as you edit. Run the one on the cursor's line with
    -- `vim.lsp.codelens.run()`.
    codelens = true,
  },
  -- How the lenses' commands run: a program in a terminal split, and debugging through
  -- nvim-dap when it is installed (with this adapter: "codelldb", "lldb" or "gdb"), else
  -- lldb or gdb in a terminal with the `uni debugger` scripts loaded.
  run = {
    uni = "uni",
    dap_adapter = "codelldb",
  },
  -- The tree-sitter grammar, built by nvim-treesitter (`:TSInstall uni`).
  -- Set `treesitter = false` if you put a prebuilt `parser/uni.so` on the runtimepath.
  treesitter = {
    url = "https://github.com/michaelessiet/uni-lang",
    branch = "main",
    location = "editors/tree-sitter-uni",
    -- A local checkout of editors/tree-sitter-uni, used instead of `url` when set.
    path = nil,
    -- Start tree-sitter highlighting, folding and indentation queries for Uni buffers.
    highlight = true,
  },
}

local function register_parser(opts)
  local ok, parsers = pcall(require, "nvim-treesitter.parsers")
  if not ok then
    return
  end

  local files = { "src/parser.c", "src/scanner.c" }

  if type(parsers.get_parser_configs) == "function" then
    -- nvim-treesitter `master` (the classic API).
    local install_info = {
      url = opts.path or opts.url,
      files = files,
      branch = opts.branch,
      generate_requires_npm = false,
      requires_generate_from_grammar = false,
    }
    if not opts.path then
      install_info.location = opts.location
    end
    parsers.get_parser_configs().uni = {
      install_info = install_info,
      filetype = "uni",
      maintainers = {},
    }
  else
    -- nvim-treesitter `main`: the parser table is rebuilt on every update.
    local function add()
      local install_info
      if opts.path then
        install_info = { path = opts.path, files = files }
      else
        install_info = { url = opts.url, branch = opts.branch, location = opts.location, files = files }
      end
      require("nvim-treesitter.parsers").uni = { install_info = install_info, tier = 2 }
    end
    add()
    vim.api.nvim_create_autocmd("User", {
      pattern = "TSUpdate",
      group = vim.api.nvim_create_augroup("uni_treesitter_parser", { clear = true }),
      callback = add,
    })
  end
end

local function start_treesitter()
  vim.api.nvim_create_autocmd("FileType", {
    pattern = "uni",
    group = vim.api.nvim_create_augroup("uni_treesitter_start", { clear = true }),
    callback = function(args)
      -- Fails quietly when the parser is not installed yet.
      pcall(vim.treesitter.start, args.buf, "uni")
    end,
  })
end

-- The commands of the server's code lenses. Their arguments are the file's URI and, for a
-- test, its name; `uni test --filter` keeps every test whose name contains it.
local function in_terminal(cmd, cwd)
  vim.cmd("botright split")
  vim.fn.termopen(cmd, { cwd = cwd })
  vim.cmd("startinsert")
end

local function debug_program(run, file, test)
  local dir = vim.fn.stdpath("cache") .. "/uni-debug"
  vim.fn.mkdir(dir, "p")
  local exe = dir .. "/" .. vim.fn.fnamemodify(file, ":t:r") .. (test and ".test" or "")
  local build = { run.uni, "build", "-g" }
  if test then
    table.insert(build, "--test")
  end
  vim.list_extend(build, { "-o", exe, file })
  local out = vim.fn.system(build)
  if vim.v.shell_error ~= 0 then
    vim.notify(out, vim.log.levels.ERROR)
    return
  end
  -- The scripts that show Uni values; `uni debugger` writes them if they are missing.
  local home = vim.env.UNI_HOME or (vim.env.HOME .. "/.uni")
  local lldb_script, gdb_script = home .. "/debug/uni_lldb.py", home .. "/debug/uni_gdb.py"
  if vim.fn.filereadable(lldb_script) == 0 then
    vim.fn.system({ run.uni, "debugger" })
  end
  local env = test and { UNI_TEST_FILTER = test } or nil
  local cwd = vim.fn.fnamemodify(file, ":h")
  local ok, dap = pcall(require, "dap")
  if ok then
    local config = { type = run.dap_adapter, request = "launch", name = "Uni", program = exe, cwd = cwd, env = env }
    if run.dap_adapter == "gdb" then
      config.setupCommands = { { text = "source " .. gdb_script } }
    else
      config.initCommands = { "command script import " .. lldb_script }
    end
    dap.run(config)
    return
  end
  local prefix = test and ("env UNI_TEST_FILTER=" .. vim.fn.shellescape(test) .. " ") or ""
  if vim.fn.executable("lldb") == 1 then
    in_terminal(prefix .. "lldb -o " .. vim.fn.shellescape("command script import " .. lldb_script) .. " " .. vim.fn.shellescape(exe), cwd)
  else
    in_terminal(prefix .. "gdb -ex " .. vim.fn.shellescape("source " .. gdb_script) .. " " .. vim.fn.shellescape(exe), cwd)
  end
end

function M.register_commands(run)
  local function file_of(command)
    return vim.uri_to_fname(command.arguments[1])
  end
  vim.lsp.commands["uni.run"] = function(command)
    local file = file_of(command)
    in_terminal({ run.uni, "run", file }, vim.fn.fnamemodify(file, ":h"))
  end
  vim.lsp.commands["uni.runTest"] = function(command)
    local file = file_of(command)
    in_terminal({ run.uni, "test", file, "--filter", command.arguments[2] }, vim.fn.fnamemodify(file, ":h"))
  end
  vim.lsp.commands["uni.debug"] = function(command)
    debug_program(run, file_of(command), nil)
  end
  vim.lsp.commands["uni.debugTest"] = function(command)
    debug_program(run, file_of(command), command.arguments[2])
  end
end

local function refresh_codelens()
  local get_clients = vim.lsp.get_clients or vim.lsp.get_active_clients
  -- No pattern: LspAttach is sent to the buffer, which a pattern would not match.
  vim.api.nvim_create_autocmd({ "LspAttach", "BufEnter", "InsertLeave", "BufWritePost" }, {
    group = vim.api.nvim_create_augroup("uni_codelens", { clear = true }),
    callback = function(args)
      if vim.bo[args.buf].filetype ~= "uni" then
        return
      end
      -- Once the server is attached: Neovim 0.9 stops refreshing a buffer for good after a
      -- refresh that no server answered.
      vim.schedule(function()
        if vim.api.nvim_buf_is_valid(args.buf) and #get_clients({ bufnr = args.buf, name = "uni" }) > 0 and args.buf == vim.api.nvim_get_current_buf() then
          pcall(vim.lsp.codelens.refresh, { bufnr = args.buf })
        end
      end)
    end,
  })
end

local function start_lsp(opts)
  if vim.lsp.config and vim.lsp.enable then
    -- Neovim 0.11+
    vim.lsp.config("uni", {
      cmd = opts.cmd,
      filetypes = { "uni" },
      root_markers = opts.root_markers,
      settings = opts.settings,
    })
    vim.lsp.enable("uni")
    return
  end

  vim.api.nvim_create_autocmd("FileType", {
    pattern = "uni",
    group = vim.api.nvim_create_augroup("uni_lsp_start", { clear = true }),
    callback = function(args)
      local name = vim.api.nvim_buf_get_name(args.buf)
      local start = name ~= "" and vim.fs.dirname(name) or vim.loop.cwd()
      local found = vim.fs.find(opts.root_markers, { upward = true, path = start })[1]
      vim.lsp.start({
        name = "uni",
        cmd = opts.cmd,
        root_dir = found and vim.fs.dirname(found) or start,
        settings = opts.settings,
      }, { bufnr = args.buf })
    end,
  })
end

function M.setup(opts)
  opts = vim.tbl_deep_extend("force", {}, M.defaults, opts or {})

  if vim.treesitter.language and vim.treesitter.language.register then
    vim.treesitter.language.register("uni", "uni")
  end

  if opts.treesitter then
    register_parser(opts.treesitter)
    if opts.treesitter.highlight then
      start_treesitter()
    end
  end

  if opts.lsp then
    start_lsp(opts.lsp)
    M.register_commands(opts.run)
    if opts.lsp.codelens then
      refresh_codelens()
    end
  end
end

return M
