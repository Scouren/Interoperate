;; s_pins.il: SfyExport ?ref nil ?pins t. Of the masters outside the library a dump holds a cell
;; record, a cv record per view, terms and pin figures, and nothing else, where the master's own
;; pins are. Draws an analogLib nmos4 and res in the lane library; the dump is
;; $SFYCHECK_WORK/out/s_pins.sfyx, and with a library in $SFYCHECK_PINS_LIB s_pins_lib.sfyx is its.

let((cv out p l in tags ok)
  out = strcat(getShellEnvVar("SFYCHECK_WORK") "/out/s_pins")
  cv = dbOpenCellViewByType(chkLib "amp" "schematic" "schematic" "w")
  schCreateInst(cv dbOpenCellViewByType("analogLib" "nmos4" "symbol") "M0" 0:0 "R0")
  schCreateInst(cv dbOpenCellViewByType("analogLib" "res" "symbol") "R0" 2:0 "R90")
  schCheck(cv)
  dbSave(cv)
  ok = chkE("SfyExport" lambda(() SfyExport(strcat(out ".sfyx") chkLib nil ?ref nil ?pins t)))
  chkThat("the dump passes" ok)
  p = infile(strcat(out ".sfyx"))
  while(gets(l p)
    when(rexMatchp("^(\"lib\"" l) in = rexMatchp("analogLib" l))
    when(in && !rexMatchp("^(\"lib\"" l)
      l = car(parseString(l "(\" "))
      unless(member(l tags) tags = cons(l tags))))
  close(p)
  tags = sort(tags 'alphalessp)
  chkLine("records of analogLib" tags)
  chkThat("pins alone" tags == list("cell" "cv" "pinfig" "term"))
  l = getShellEnvVar("SFYCHECK_PINS_LIB")
  when(l && ddGetObj(l)
    chkThat(strcat("library " l)
      SfyExport(strcat(out "_lib.sfyx") l nil ?ref nil ?pins t))))
