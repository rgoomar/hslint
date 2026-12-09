{-# LANGUAGE OverloadedRecordUpdate, RebindableSyntax, OverloadedRecordDot #-}
module M where
f (x { M.a = 1 }) = 1
