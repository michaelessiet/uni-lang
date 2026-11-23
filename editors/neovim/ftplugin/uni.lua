if vim.b.did_ftplugin then
  return
end
vim.b.did_ftplugin = 1

local bo = vim.bo
bo.commentstring = "// %s"
bo.comments = ":///,://"
bo.shiftwidth = 4
bo.tabstop = 4
bo.softtabstop = 4
bo.expandtab = true
bo.suffixesadd = ".uni"

vim.b.undo_ftplugin = "setlocal commentstring< comments< shiftwidth< tabstop< softtabstop< expandtab< suffixesadd<"
