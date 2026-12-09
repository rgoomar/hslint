{-# LANGUAGE RecordWildCards, TransformListComp #-}
module M where
recs3 = [a | Rec {..} <- [Rec 1], then group b \cases y a using groupWith]
