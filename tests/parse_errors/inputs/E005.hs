{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (case x of { _ -> y.z }) = 1
